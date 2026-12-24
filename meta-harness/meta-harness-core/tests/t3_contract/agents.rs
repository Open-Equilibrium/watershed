use super::*;

async fn change_at(
    host: &remote::Host,
    thread: &remote::Thread,
    key: &str,
    index: usize,
) -> AgentChange {
    let noticed = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(change) = host.agent_changes(key).await.unwrap().get(index) {
                return change.clone();
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    });
    if let Ok(change) = noticed.await {
        return change;
    }
    let wait = Duration::from_secs(5);
    let changes = tokio::time::timeout(wait, host.agent_changes(key)).await;
    let turns = tokio::time::timeout(wait, thread.turns()).await;
    panic!("change {index} is not noticed within a minute: {changes:?}, {turns:?}")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_agent_goes_on_in_a_fresh_thread_and_a_restart_keeps_it_there() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    rename(&host, "Avalon").await.unwrap();
    let project = host.project(&repo).await.unwrap();
    let first = project.open(&created.thread).await.unwrap();
    wait(&first, completed(1)).await;
    let routine = host
        .agent_routine_add("news-bot", every_hour("Morning", "Check the feeds."))
        .await
        .unwrap();

    let mut announcements = host.agent_announcements().await.unwrap();

    tell(&first, "fill").await;
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            announcements
                .recv()
                .await
                .expect("the announcement stream stays open");
            if host.agents().await.unwrap()[0].generation == 1 {
                return;
            }
        }
    })
    .await
    .expect("the rollover is announced");
    let moved = settle("the routines are on the fresh thread", async || {
        let agent = host.agents().await.unwrap().remove(0);
        agent.previous.is_none().then_some(agent)
    })
    .await;
    assert_eq!(moved.generation, 1);
    let rollover = settle("the rollover thread is listed", async || {
        project
            .threads()
            .await
            .unwrap()
            .into_iter()
            .find(|listed| listed.id == moved.thread)
    })
    .await;
    assert_eq!(
        rollover.title, "Avalon",
        "it rolls over under its display name"
    );
    let next = project.open(&moved.thread).await.unwrap();
    let opened = wait(&next, completed(1)).await;

    assert!(created.memory.is_dir());
    assert_ne!(moved.thread, created.thread);
    let item = &opened.transcript[0];
    assert_eq!(item.detail, ItemDetail::Opening { handoff: true });
    assert_eq!(item.text, "", "Liquid shows no opening text");
    let opening = &opened.turns[0].prompt;
    assert!(opening.contains("Keep the news page current."), "{opening}");
    assert!(opening.contains(&created.memory.display().to_string()));
    assert!(opening.contains("Imported conversation history"));
    let routines = host.agent_routines("news-bot").await.unwrap();
    let ids: Vec<&str> = routines.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, [routine.id.as_str()]);
    assert!(first.automations().await.unwrap().current().is_empty());

    service.stop().await;
    drop(host);
    let (service, host) = start_service(&home).await;
    assert_eq!(host.agents().await.unwrap()[0].thread, moved.thread);
    host.agent_remove("news-bot").await.unwrap();
    assert!(host.agents().await.unwrap().is_empty());
    let project = host.project(&repo).await.unwrap();
    let next = project.open(&moved.thread).await.unwrap();
    assert!(next.automations().await.unwrap().current().is_empty());
    assert!(created.memory.is_dir(), "the memory stays");
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_names_itself_and_its_own_changes_can_be_undone_or_wait() {
    let (_dir, repo, home) = fixture();
    let (_, host) = &start_service(&home).await;
    let created = host
        .agent_create(NewAgent {
            name: None,
            root: repo.to_string_lossy().into_owned(),
            model: model(),
            permissions: Permissions::FullAccess,
            instructions: String::new(),
            request: Some("instruct".to_owned()),
            thread: None,
            set: Default::default(),
        })
        .await
        .unwrap();
    let project = host.project(&repo).await.unwrap();
    let thread = project.open(&created.thread).await.unwrap();
    let opened = wait(&thread, completed(1)).await;
    assert_eq!(
        opened.transcript[0].text, "instruct",
        "Liquid shows the person's words"
    );
    let named = settle("the agent names itself after its first turn", async || {
        host.agents()
            .await
            .unwrap()
            .into_iter()
            .next()
            .filter(|a| a.named)
    })
    .await;
    assert_eq!(named.title, "news-bot");
    assert_eq!(named.memory, created.memory);
    let key = named.id.clone();
    let changes = host.agent_changes(&key).await.unwrap();
    let kinds: Vec<AgentChangeKind> = changes.clone().into_iter().map(|c| c.kind).collect();
    assert_eq!(
        kinds,
        [AgentChangeKind::Name, AgentChangeKind::Instructions]
    );
    assert_eq!(changes[1].turn, Some(1));

    let routine = host
        .agent_routine_add(&key, every_hour("Morning", "reinstruct"))
        .await
        .unwrap();
    thread
        .set_automation_delivery(&routine.id, Delivery::SteerOrStart)
        .await
        .unwrap();
    let steering = thread.automations().await.unwrap().current();
    assert_eq!(steering[0].delivery, Some(Delivery::SteerOrStart));
    host.agent_undo(&key, changes[1].id).await.unwrap();
    assert_eq!(host.agent_instructions(&key).await.unwrap(), "");
    assert!(host.agent_undo(&key, changes[1].id).await.is_err());
    let after = host.agent_changes(&key).await.unwrap();
    assert_eq!(after.len(), 2, "the person's changes are not the agent's");
    assert!(after[1].undone);

    thread.run_automation_now(&routine.id).await.unwrap();
    wait(&thread, completed(2)).await;
    let held = change_at(host, &thread, &key, 2).await;
    assert_eq!(held.kind, AgentChangeKind::Instructions);
    assert!(held.held, "a change from a routine waits for approval");
    assert_eq!(
        host.agent_instructions(&key).await.unwrap(),
        "",
        "and is undone until then"
    );
    host.agent_apply(&key, held.id).await.unwrap();
    assert_eq!(
        host.agent_instructions(&key).await.unwrap(),
        "# news-bot\n\nRead the feeds twice.\n"
    );
    assert!(!host.agent_changes(&key).await.unwrap()[2].held);
    assert!(host.agent_apply(&key, held.id).await.is_err());

    let stopped = host
        .agent_routine_add(&key, every_hour("Stopped", "rewrite-wait"))
        .await
        .unwrap();
    thread.run_automation_now(&stopped.id).await.unwrap();
    until_running(&thread).await;
    settle(
        "the stopped routine run rewrites the instructions first",
        async || {
            (host.agent_instructions(&key).await.unwrap()
                == "# news-bot\n\nRead the feeds three times.\n")
                .then_some(())
        },
    )
    .await;
    thread.stop().await.unwrap();
    let aborted = change_at(host, &thread, &key, 3).await;
    assert!(aborted.held, "a routine run that was stopped is held too");
    assert_eq!(
        host.agent_instructions(&key).await.unwrap(),
        "# news-bot\n\nRead the feeds twice.\n"
    );
    host.agent_set_instructions(&key, "# news-bot\n\nRead.\n")
        .await
        .unwrap();
    assert!(
        host.agent_apply(&key, aborted.id).await.is_err(),
        "a held change does not overwrite what changed since"
    );
    host.agent_undo(&key, aborted.id).await.unwrap();
    assert_eq!(
        host.agent_instructions(&key).await.unwrap(),
        "# news-bot\n\nRead.\n",
        "discarding a held change keeps the current instructions"
    );
    host.agent_routine_remove(&key, &stopped.id).await.unwrap();

    let chat = project
        .start(start(
            "Fix the move dialog",
            Workspace::Checkout,
            Permissions::FullAccess,
        ))
        .await
        .unwrap();
    wait(&chat, completed(1)).await;
    let message = host
        .agent_mention(&key, &repo.to_string_lossy(), chat.id(), "Is main green?")
        .await
        .unwrap();
    let answered = wait(&thread, completed(3)).await;
    let asked = answered
        .turns
        .iter()
        .find(|turn| turn.prompt.contains("Is main green?"))
        .expect("the mention is a turn of the agent");
    assert!(asked.prompt.contains("t3-context://v1/thread/"));
    let mentions = host.agent_mentions(chat.id()).await.unwrap();
    assert_eq!(
        (
            mentions[0].name.as_str(),
            mentions[0].title.as_str(),
            mentions[0].message.as_str(),
            mentions[0].answered,
            mentions[0].answer.as_str()
        ),
        (
            named.name.as_str(),
            "news-bot",
            message.as_str(),
            true,
            "Done."
        )
    );

    host.agent_remove(&key).await.unwrap();
    assert!(host.agent_mentions(chat.id()).await.unwrap().is_empty());
}

async fn held_rename(host: &remote::Host, thread: &remote::Thread) {
    wait(thread, completed(1)).await;
    let routine = host
        .agent_routine_add("news-bot", every_hour("Rename", "rename"))
        .await
        .unwrap();

    thread.run_automation_now(&routine.id).await.unwrap();
    let stale = settle("the held rename waits", async || {
        host.agent_changes("news-bot")
            .await
            .unwrap()
            .into_iter()
            .find(|c| c.kind == AgentChangeKind::Name && c.held)
    })
    .await;
    rename(host, "news-room").await.unwrap();
    assert!(
        host.agent_apply("news-bot", stale.id).await.is_err(),
        "a held rename does not overwrite a newer rename"
    );
    assert_eq!(host.agents().await.unwrap()[0].title, "news-room");

    thread.run_automation_now(&routine.id).await.unwrap();
    let stale = stale.id;
    let current = settle("the next rename waits", async || {
        host.agent_changes("news-bot")
            .await
            .unwrap()
            .into_iter()
            .find(|c| c.kind == AgentChangeKind::Name && c.held && c.id > stale)
    })
    .await;
    host.agent_apply("news-bot", current.id).await.unwrap();
    assert_eq!(host.agents().await.unwrap()[0].title, "news-desk");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_changes_by_hand_and_by_its_routines_without_losing_an_edit() {
    let (_dir, repo, home) = fixture();
    let (_, host) = &start_service(&home).await;
    let mut invalid = news_bot(&repo);
    invalid.model.instance = "no-such-instance".into();
    assert!(host.agent_create(invalid.clone()).await.is_err());
    assert!(host.agents().await.unwrap().is_empty());
    let mut announcements = host.agent_announcements().await.unwrap();
    let agent = host.agent_create(news_bot(&repo)).await.unwrap();
    announced(&mut announcements).await;
    assert!(
        host.agent_update("news-bot", None, None, Some(invalid.model), None, None)
            .await
            .is_err()
    );
    assert_eq!(host.agents().await.unwrap()[0].model, news_bot(&repo).model);
    let before = host.agent_instructions("news-bot").await.unwrap();
    let rejected = host
        .agent_update(
            "news-bot",
            Some("Avalon".to_owned()),
            Some("x".repeat(201)),
            None,
            None,
            None,
        )
        .await;
    assert!(rejected.is_err(), "the icon is refused");
    assert_eq!(host.agents().await.unwrap()[0].title, "news-bot");
    assert_eq!(host.agent_instructions("news-bot").await.unwrap(), before);
    let project = host.project(&repo).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    let (_, mut events) = thread.subscribe().await.unwrap();
    host.agent_update("news-bot", None, None, None, None, None)
        .await
        .unwrap();
    rename(host, "Avalon").await.unwrap();
    let changed = |event: &meta_harness_core::ThreadEvent| {
        matches!(event.event, meta_harness_core::AgentEvent::AgentChanged)
    };
    let mut next_change = async || {
        loop {
            let event = events
                .recv()
                .await
                .unwrap()
                .expect("thread events stay open");
            if changed(&event) {
                return;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(60), next_change())
        .await
        .expect("the rename is announced on its thread");
    assert_eq!(host.agents().await.unwrap()[0].title, "Avalon");
    let repeated = tokio::time::timeout(Duration::from_secs(2), next_change()).await;
    assert!(
        repeated.is_err(),
        "the update that changed nothing is not announced"
    );
    held_rename(host, &thread).await;
    tasks(host, &thread).await;
    edited_during_a_routine_run(host, &thread).await;
    let mut removals = host.agent_announcements().await.unwrap();
    host.agent_remove("news-bot").await.unwrap();
    announced(&mut removals).await;
}

async fn edited_during_a_routine_run(host: &remote::Host, thread: &remote::Thread) {
    let add = async |title, prompt| {
        let routine = every_hour(title, prompt);
        let added = host.agent_routine_add("news-bot", routine).await.unwrap();
        (added.id, every_hour(title, prompt).schedule)
    };
    let (feeds, hourly) = add("Feeds", "Read.").await;
    let (runner, _) = add("Runner", "rewrite-task-wait").await;
    let before = host.agent_changes("news-bot").await.unwrap().len();
    let live = async || {
        let tasks = host.watch_scheduled_tasks().await.unwrap().current();
        let mut tasks = tasks.into_iter();
        tasks.find(|task| task.automation.id == feeds).unwrap()
    };
    thread.run_automation_now(&runner).await.unwrap();
    let rewritten = settle("the routine run rewrites the other routine", async || {
        Some(live().await).filter(|task| task.prompt == "Read everything.")
    })
    .await;
    assert_eq!(rewritten.automation.title, "All feeds");
    assert_ne!(rewritten.automation.schedule, hourly);

    let renamed = TaskEdit {
        title: Some("Morning feeds".to_owned()),
        ..TaskEdit::default()
    };
    for change in [
        TaskChange::Enabled(false),
        TaskChange::Delivery(Delivery::SteerOrStart),
        TaskChange::Edit(renamed.into()),
    ] {
        host.change_task(&feeds, change).await.unwrap();
    }
    let changed = live().await;
    assert_eq!(changed.automation.title, "Morning feeds");
    assert_eq!(changed.prompt, "Read everything.");
    assert_eq!(
        changed.automation.schedule, rewritten.automation.schedule,
        "an edit leaves what the person did not touch"
    );

    thread.stop().await.unwrap();
    let held = change_at(host, thread, "news-bot", before).await;
    assert_eq!(held.kind, AgentChangeKind::RoutineChanged);
    assert!(held.held, "the agent's own change still waits for approval");
    let kept = live().await;
    assert_eq!(kept.prompt, "Read.");
    assert_eq!(kept.automation.schedule, hourly);
    assert_eq!(kept.automation.title, "Morning feeds");
    assert!(!kept.automation.enabled);
    assert_eq!(kept.automation.delivery, Some(Delivery::SteerOrStart));
    assert_eq!(
        host.agent_changes("news-bot").await.unwrap().len(),
        before + 1
    );
}

async fn tasks(host: &remote::Host, thread: &remote::Thread) {
    let digest = NewRoutine {
        id: Some("contract-digest".to_owned()),
        ..every_hour("Digest", "Sum up.")
    };
    let add = host.agent_routine_add("news-bot", digest.clone());
    let added = add.await.unwrap();
    let again = host.agent_routine_add("news-bot", digest).await.unwrap();
    assert_eq!(again, added);
    let routines = host.agent_routines("news-bot").await.unwrap();
    let same = routines.iter().filter(|routine| routine.title == "Digest");
    assert_eq!(same.count(), 1, "a repeated save makes no second routine");
    let before = host.agent_changes("news-bot").await.unwrap().len();
    let mut listed = host.watch_scheduled_tasks().await.unwrap();
    let find = |tasks: Vec<ScheduledTask>| {
        let mut tasks = tasks.into_iter();
        tasks.find(|task| task.automation.id == added.id)
    };
    let task = find(listed.current()).expect("the routine is a scheduled task of the host");
    assert_eq!(task.prompt, "Sum up.");
    assert_eq!(task.thread.as_deref(), Some(thread.id()));

    let edit = TaskEdit {
        title: Some("Weekly digest".to_owned()),
        prompt: Some("Sum up the week.".to_owned()),
        schedule: Some(task.automation.schedule.clone()),
        delivery: Some(Delivery::SteerOrStart),
        ..TaskEdit::default()
    };
    let webhook = host
        .change_task(&added.id, TaskChange::Edit(edit.into()))
        .await;
    assert_eq!(webhook.unwrap(), None);
    let setup = TaskEdit {
        permissions: Some(Permissions::Supervised),
        ..TaskEdit::default()
    };
    let refused = host
        .change_task(&added.id, TaskChange::Edit(setup.into()))
        .await;
    assert_refused(refused, "Change them on the agent.");
    let taken = NewTask {
        id: Some(added.id.clone()),
        title: "Taken".to_owned(),
        prompt: "Go".to_owned(),
        schedule: task.automation.schedule.clone(),
        delivery: Delivery::Queue,
        filters: Vec::new(),
        signature: None,
        setup: task.setup.clone().unwrap(),
    };
    assert_refused(host.add_task(taken).await, "Change them on the agent.");
    host.change_task(&added.id, TaskChange::Enabled(false))
        .await
        .unwrap();
    let edited = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let task = find(listed.changed().await.expect("the list stays open")).unwrap();
            if !task.automation.enabled {
                return task;
            }
        }
    })
    .await
    .expect("the open list hears the change");
    assert_eq!(edited.automation.title, "Weekly digest");
    assert_eq!(edited.prompt, "Sum up the week.");
    assert_eq!(edited.automation.schedule, task.automation.schedule);
    assert_eq!(edited.automation.delivery, Some(Delivery::SteerOrStart));
    assert_eq!(edited.thread, task.thread);

    host.change_task(&added.id, TaskChange::Delete)
        .await
        .unwrap();
    let gone = host.change_task(&added.id, TaskChange::RunNow).await;
    assert_eq!(gone.unwrap_err(), "This scheduled task no longer exists.");
    tell(thread, "reinstruct").await;
    change_at(host, thread, "news-bot", before + 1).await;
    let changes = host.agent_changes("news-bot").await.unwrap();
    let kinds: Vec<_> = changes[before..].iter().map(|change| change.kind).collect();
    assert_eq!(
        kinds,
        [AgentChangeKind::Name, AgentChangeKind::Instructions],
        "what a person changes on the page is not the agent's change"
    );
}

async fn said(thread: &remote::Thread, turns: usize) -> String {
    tell(thread, "offered").await;
    let snapshot = wait(thread, completed(turns)).await;
    snapshot.transcript.last().unwrap().text.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn threads_and_agents_follow_their_capability_set_through_every_change() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let begin = async |text: &str, set: SetChoice| {
        let begun = StartThread {
            set,
            ..start(text, Workspace::Checkout, Permissions::FullAccess)
        };
        project.start(begun).await.unwrap()
    };
    let old = begin("Go", SetChoice::Default).await;
    wait(&old, completed(1)).await;
    assert_eq!(old.snapshot().await.unwrap().tools, None);
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let first = project.open(&created.thread).await.unwrap();
    wait(&first, completed(1)).await;

    let everyday = || ThreadSet::Id("everyday".to_owned());
    let hiring = || ThreadSet::Id("hiring".to_owned());
    let hire = || Some(SetChoice::Id("hiring".to_owned()));
    let both = |servers| vec![set_of("everyday", servers), set_of("hiring", &["beta"])];
    apply_sets(&host, "w1", both(&["alpha"])).await;
    on_set(&old, everyday(), &["alpha"]).await;
    on_set(&first, everyday(), &["alpha"]).await;
    let bound = host.agents().await.unwrap()[0].set.clone();
    assert_eq!(bound.as_deref(), Some("everyday"));
    assert_eq!(said(&old, 2).await, "offered: alpha");

    let fresh = begin("Go", SetChoice::Default).await;
    on_set(&fresh, everyday(), &["alpha"]).await;
    let unknown = begin("Go", SetChoice::Id("gone".to_owned())).await;
    on_set(&unknown, ThreadSet::None, &[]).await;
    let copy = project.open(&old.fork(1, None).await.unwrap()).await;
    on_set(&copy.unwrap(), everyday(), &["alpha"]).await;

    tell(&first, "wait").await;
    until_running(&first).await;
    let update = async |set| {
        let update = host.agent_update("news-bot", None, None, None, None, set);
        update.await
    };
    assert_refused(update(hire()).await, "Tools can change once");
    let kept = host.agents().await.unwrap()[0].set.clone();
    assert_eq!(kept.as_deref(), Some("everyday"));
    apply_sets(&host, "w1", both(&["alpha", "beta"])).await;
    on_set(&old, everyday(), &["alpha", "beta"]).await;
    let shown = first.snapshot().await.unwrap().tools.unwrap();
    assert!(shown.pending, "a working thread waits for its turn's end");
    assert_eq!(overrides(&first).await, json!({"alpha": true}));
    first.stop().await.unwrap();
    on_set(&first, everyday(), &["alpha", "beta"]).await;

    let updated = update(hire()).await.unwrap();
    assert_eq!(updated.set.as_deref(), Some("hiring"));
    on_set(&first, hiring(), &["beta"]).await;
    tell(&first, "fill").await;
    let next = settle("the agent has its next thread", async || {
        let agent = host.agents().await.unwrap().remove(0);
        (agent.generation == 1 && agent.previous.is_none()).then_some(agent)
    })
    .await;
    assert_eq!(next.set.as_deref(), Some("hiring"));
    let next = project.open(&next.thread).await.unwrap();
    on_set(&next, hiring(), &["beta"]).await;

    let second = NewAgent {
        name: Some("scout".to_owned()),
        set: SetChoice::Id("hiring".to_owned()),
        ..news_bot(&repo)
    };
    let second = host.agent_create(second).await.unwrap();
    assert_eq!(second.set.as_deref(), Some("hiring"));
    let second = project.open(&second.thread).await.unwrap();
    on_set(&second, hiring(), &["beta"]).await;

    let bound = || -> i64 {
        rusqlite::Connection::open(home.join("meta-harness.sqlite"))
            .unwrap()
            .query_row("SELECT count(*) FROM thread_set", [], |row| row.get(0))
            .unwrap()
    };
    let before = bound();
    let base = "no-such-branch".to_owned();
    let nowhere = Workspace::NewWorktree { base, branch: None };
    let id = "thread-0123456789abcdef01234567".to_owned();
    let lost = StartThread {
        set: SetChoice::None,
        thread: Some(id.clone()),
        ..start("Go", nowhere, Permissions::FullAccess)
    };
    assert!(project.start(lost).await.is_err());
    assert!(project.delete_unused(&id).await.unwrap());
    assert_eq!(bound(), before, "a start that failed leaves no set behind");

    let listed = project.threads().await.unwrap();
    let delete = async |id: &str| {
        let thread = listed.iter().find(|listed| listed.id == id).unwrap();
        project.delete(thread, false).await.unwrap();
    };
    delete(fresh.id()).await;
    assert_eq!(bound(), before - 1, "a deleted thread leaves no set behind");
    delete(second.id()).await;
    assert_eq!(bound(), before - 1, "an agent keeps the set of its thread");

    apply_sets(&host, "w1", vec![set_of("everyday", &["alpha"])]).await;
    on_set(&next, ThreadSet::None, &[]).await;
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_launch_gives_a_thread_its_earlier_capability_set_back() {
    let (dir, repo, _) = fixture();
    let (_service, host) = start_service(dir.path()).await;
    let sets = vec![set_of("everyday", &["alpha"]), set_of("hiring", &["beta"])];
    apply_sets(&host, "w1", sets).await;
    let project = host.project(&repo).await.unwrap();
    let id = "thread-0123456789abcdef01234567".to_owned();
    let too_long = "x".repeat(200_000);
    let failing = |set: &str| StartThread {
        thread: Some(id.clone()),
        set: SetChoice::Id(set.to_owned()),
        ..start(&too_long, Workspace::Checkout, Permissions::FullAccess)
    };
    assert!(project.start(failing("hiring")).await.is_err());
    let thread = project.open(&id).await.unwrap();
    on_set(&thread, ThreadSet::Id("hiring".to_owned()), &["beta"]).await;
    assert!(project.start(failing("everyday")).await.is_err());
    on_set(&thread, ThreadSet::Id("hiring".to_owned()), &["beta"]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_whose_thread_started_stays_when_what_follows_the_start_fails() {
    let (dir, repo, _) = fixture();
    let (_service, host) = start_service(dir.path()).await;
    let store = rusqlite::Connection::open(dir.path().join("meta-harness.sqlite")).unwrap();
    store
        .execute_batch(
            "CREATE TRIGGER refuse_sources BEFORE INSERT ON thread_start
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    store.execute_batch("DROP TRIGGER refuse_sources").unwrap();
    assert_eq!(host.agents().await.unwrap()[0].id, created.id);
    assert!(created.memory.join("instructions.md").is_file());
    let project = host.project(&repo).await.unwrap();
    let thread = project.open(&created.thread).await.unwrap();
    wait(&thread, completed(1)).await;
}
