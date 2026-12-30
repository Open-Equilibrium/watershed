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
        .set_automation_delivery(
            &routine.id,
            &stamp_of(host, &routine.id).await,
            Delivery::SteerOrStart,
        )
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

    run_live(&thread, &routine.id).await.unwrap();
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
    run_live(&thread, &stopped.id).await.unwrap();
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
    let made = stamp_of(host, &stopped.id).await;
    host.agent_routine_remove(&key, &stopped.id, &made)
        .await
        .unwrap();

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

    run_live(thread, &routine.id).await.unwrap();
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

    run_live(thread, &routine.id).await.unwrap();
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
        host.agent_update("news-bot", None, None, Some(&invalid.model), None, None)
            .await
            .is_err()
    );
    assert_eq!(host.agents().await.unwrap()[0].model, news_bot(&repo).model);
    let before = host.agent_instructions("news-bot").await.unwrap();
    let rejected = host
        .agent_update(
            "news-bot",
            Some("Avalon"),
            Some(&"x".repeat(201)),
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
        let tasks = host.watch_scheduled_tasks().await.unwrap().current().tasks;
        let mut tasks = tasks.into_iter();
        tasks.find(|task| task.automation.id == feeds).unwrap()
    };
    run_live(thread, &runner).await.unwrap();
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
        let made = &rewritten.automation.created_at;
        host.change_task(&feeds, made, change).await.unwrap();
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
    let task = find(listed.current().tasks).expect("the routine is a scheduled task of the host");
    assert_eq!(task.prompt, "Sum up.");
    assert_eq!(task.thread.as_deref(), Some(thread.id()));

    let made = task.automation.created_at.as_str();
    let edit = TaskEdit {
        title: Some("Weekly digest".to_owned()),
        prompt: Some("Sum up the week.".to_owned()),
        schedule: Some(task.automation.schedule.clone()),
        delivery: Some(Delivery::SteerOrStart),
        ..TaskEdit::default()
    };
    let webhook = host
        .change_task(&added.id, made, TaskChange::Edit(edit.into()))
        .await;
    assert_eq!(webhook.unwrap(), None);
    let setup = TaskEdit {
        permissions: Some(Permissions::Supervised),
        ..TaskEdit::default()
    };
    let refused = host
        .change_task(&added.id, made, TaskChange::Edit(setup.into()))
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
    host.change_task(&added.id, made, TaskChange::Enabled(false))
        .await
        .unwrap();
    let edited = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let task = find(listed.changed().await.expect("the list stays open").tasks).unwrap();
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

    host.change_task(&added.id, made, TaskChange::Delete)
        .await
        .unwrap();
    let gone = host.change_task(&added.id, made, TaskChange::RunNow).await;
    assert_eq!(gone.unwrap_err(), TASK_CHANGED);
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

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_retry_keeps_the_operators_mode_and_pause() {
    let (dir, repo, _) = fixture();
    let home = dir.path();
    let (_service, host) = start_service(home).await;
    host.agent_create(news_bot(&repo)).await.unwrap();
    let routine = NewRoutine {
        id: Some("contract-retry".into()),
        ..every_hour("Morning", "Read.")
    };
    let added = host
        .agent_routine_add("news-bot", routine.clone())
        .await
        .unwrap();
    let mut saved = t3_tasks(home).await.remove(0);
    saved["runtimeMode"] = json!("approval-required");
    saved["enabled"] = json!(false);
    t3_call(home, "scheduledTasks.upsert", saved).await;
    assert_eq!(
        host.agent_routine_add("news-bot", routine.clone())
            .await
            .unwrap(),
        added
    );
    let mut rescheduled = routine.clone();
    rescheduled.schedule.every_ms = Some(7_200_000);
    for changed in [
        rescheduled,
        NewRoutine {
            prompt: "Write.".into(),
            ..routine
        },
    ] {
        assert_refused(
            host.agent_routine_add("news-bot", changed).await,
            "Edit the existing",
        );
    }
    let kept = host.agent_routines("news-bot").await.unwrap().remove(0);
    assert_eq!(kept.runtime_mode, "approval-required");
    assert!(!kept.enabled);
}

#[tokio::test(flavor = "multi_thread")]
async fn holding_a_rewrite_preserves_the_operators_restrictions() {
    let (_dir, repo, home) = fixture();
    let (_service, direct) = start_service(&home).await;
    let host = direct.clone().for_liquid();
    let agent = host.agent_create(news_bot(&repo)).await.unwrap();
    let thread = host
        .project(&repo)
        .await
        .unwrap()
        .open(&agent.thread)
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    let feeds = host
        .agent_routine_add(
            "news-bot",
            NewRoutine {
                id: Some("feeds".into()),
                ..every_hour("Feeds", "Read.")
            },
        )
        .await
        .unwrap();
    let runner = host
        .agent_routine_add(
            "news-bot",
            NewRoutine {
                id: Some("runner".into()),
                ..every_hour("Runner", "rewrite-task-wait")
            },
        )
        .await
        .unwrap();
    let before = host.agent_changes("news-bot").await.unwrap().len();
    let live = async || {
        t3_tasks(&home)
            .await
            .into_iter()
            .find(|task| task["id"] == feeds.id)
            .unwrap()
    };
    let original = live().await;
    run_live(&thread, &runner.id).await.unwrap();
    let mut edited = settle("the routine changes the prompt", async || {
        Some(live().await).filter(|task| task["prompt"] == "Read everything.")
    })
    .await;
    edited["runtimeMode"] = json!("approval-required");
    edited["enabled"] = json!(false);
    edited["gateScript"] = json!("test -f allowed");
    t3_call(&home, "scheduledTasks.upsert", edited).await;
    thread.stop().await.unwrap();
    let held = change_at(&host, &thread, "news-bot", before).await;
    assert!(held.held);
    let kept = live().await;
    for key in ["prompt", "title", "schedule"] {
        assert_eq!(kept[key], original[key], "{key}");
    }
    assert_eq!(kept["runtimeMode"], "approval-required");
    assert_eq!(kept["enabled"], false);
    assert_eq!(kept["gateScript"], "test -f allowed");
    assert!(!held.applies);
    let refused = host.agent_apply("news-bot", held.id).await;
    assert_refused(refused, "Full Access");
    assert_eq!(live().await, kept);
    direct.agent_apply("news-bot", held.id).await.unwrap();
    let applied = live().await;
    assert_eq!(applied["prompt"], "Read everything.");
    assert_eq!(applied["runtimeMode"], "approval-required");
    assert_eq!(applied["enabled"], false);
    assert_eq!(applied["gateScript"], "test -f allowed");
    let refused = host.agent_undo("news-bot", held.id).await;
    assert_refused(refused, "Full Access");
    assert_eq!(live().await, applied);
    direct.agent_undo("news-bot", held.id).await.unwrap();
    assert_eq!(live().await["prompt"], "Read.");
}

#[tokio::test(flavor = "multi_thread")]
async fn routine_approval_and_undo_cannot_restore_more_access() {
    let (dir, repo, _) = fixture();
    let home = dir.path();
    let (_service, host) = start_service(home).await;
    let agent = host.agent_create(news_bot(&repo)).await.unwrap();
    let thread = host
        .project(&repo)
        .await
        .unwrap()
        .open(&agent.thread)
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    let added = host
        .agent_routine_add("news-bot", every_hour("Morning", "Read."))
        .await
        .unwrap();
    let mut saved = t3_tasks(home).await.remove(0);
    let mut changed = saved.clone();
    changed["title"] = json!("Later");
    let apply = record_routine(
        home,
        AgentChangeKind::RoutineChanged,
        true,
        Some(&saved),
        Some(&changed),
    );
    let undo = record_routine(
        home,
        AgentChangeKind::RoutineChanged,
        false,
        Some(&changed),
        Some(&saved),
    );
    let removed = record_routine(
        home,
        AgentChangeKind::RoutineRemoved,
        false,
        Some(&saved),
        None,
    );
    saved["runtimeMode"] = json!("approval-required");
    let raised = record_routine(
        home,
        AgentChangeKind::RoutineChanged,
        true,
        Some(&saved),
        Some(&changed),
    );
    t3_call(home, "scheduledTasks.upsert", saved).await;
    assert!(host.agent_apply("news-bot", raised).await.is_err());
    assert!(host.agent_apply("news-bot", apply).await.is_err());
    assert!(host.agent_undo("news-bot", undo).await.is_err());
    assert_eq!(t3_tasks(home).await[0]["runtimeMode"], "approval-required");
    let made = stamp_of(&host, &added.id).await;
    host.agent_routine_remove("news-bot", &added.id, &made)
        .await
        .unwrap();
    thread
        .set_permissions(Permissions::Supervised)
        .await
        .unwrap();
    assert!(host.agent_undo("news-bot", removed).await.is_err());
    assert!(t3_tasks(home).await.is_empty());
    thread
        .set_permissions(Permissions::FullAccess)
        .await
        .unwrap();
    host.agent_undo("news-bot", removed).await.unwrap();
    let restored = t3_tasks(home).await.remove(0);
    assert_eq!(restored["title"], "Morning");
    changed["createdAt"] = restored["createdAt"].clone();
    let apply = record_routine(
        home,
        AgentChangeKind::RoutineChanged,
        true,
        Some(&restored),
        Some(&changed),
    );
    let undo = record_routine(
        home,
        AgentChangeKind::RoutineChanged,
        false,
        Some(&changed),
        Some(&restored),
    );
    for (field, value) in [("sendMode", "auto"), ("gateScript", "test -f allowed")] {
        let mut edited = restored.clone();
        edited[field] = json!(value);
        t3_call(home, "scheduledTasks.upsert", edited).await;
        assert_refused(host.agent_apply("news-bot", apply).await, "changed");
        assert_refused(host.agent_undo("news-bot", undo).await, "changed");
        assert_eq!(t3_tasks(home).await[0][field], value);
    }
}

pub(super) fn record_routine(
    home: &Path,
    kind: AgentChangeKind,
    held: bool,
    before: Option<&serde_json::Value>,
    after: Option<&serde_json::Value>,
) -> i64 {
    let store = handoff::store(home, ".");
    store
        .execute(
            "INSERT INTO agent_change (agent, thread, turn, kind, before, after, created_ms, held)
             SELECT id, thread, 1, ?1, ?2, ?3, 0, ?4 FROM agent_profile",
            rusqlite::params![
                json!(kind).to_string(),
                before.map(ToString::to_string),
                after.map(ToString::to_string),
                held
            ],
        )
        .unwrap();
    store.last_insert_rowid()
}

#[tokio::test(flavor = "multi_thread")]
async fn generic_apply_cannot_edit_a_replacement() {
    generic_replacement(AgentChangeKind::RoutineChanged, true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn generic_undo_cannot_edit_a_replacement() {
    generic_replacement(AgentChangeKind::RoutineChanged, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn generic_apply_cannot_delete_a_replacement() {
    generic_replacement(AgentChangeKind::RoutineRemoved, true).await;
}

async fn generic_replacement(kind: AgentChangeKind, held: bool) {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let agent = host.agent_create(news_bot(&repo)).await.unwrap();
    let thread = host
        .project(&repo)
        .await
        .unwrap()
        .open(&agent.thread)
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    owned_routine(&host, "target", "Read.").await;
    let original = t3_tasks(&home).await.remove(0);
    let mut edited = original.clone();
    edited["title"] = json!("Later");
    let target = (kind == AgentChangeKind::RoutineChanged).then_some(&edited);
    let stale = if held {
        record_routine(&home, kind, true, Some(&original), target)
    } else {
        record_routine(&home, kind, false, target, Some(&original))
    };

    let made = original["createdAt"].as_str().unwrap();
    host.agent_routine_remove("news-bot", "target", made)
        .await
        .unwrap();
    let add = record_routine(
        &home,
        AgentChangeKind::RoutineAdded,
        true,
        None,
        Some(&original),
    );
    host.agent_apply("news-bot", add).await.unwrap();
    let replacement = t3_tasks(&home).await.remove(0);
    assert_eq!(replacement["id"], original["id"]);
    assert_ne!(replacement["createdAt"], original["createdAt"]);
    let changes = host.agent_changes("news-bot").await.unwrap();
    let applied = changes.iter().find(|c| c.id == add).unwrap();
    let saved: serde_json::Value = serde_json::from_str(applied.after.as_deref().unwrap()).unwrap();
    assert_eq!(saved["createdAt"], replacement["createdAt"]);
    assert!(baseline_tasks(&home).contains(&saved));
    assert!(
        host.clone()
            .for_liquid()
            .agent_routines("news-bot")
            .await
            .unwrap()
            .is_empty()
    );
    if held {
        assert_refused(host.agent_apply("news-bot", stale).await, "changed");
        host.agent_undo("news-bot", stale).await.unwrap();
    } else {
        assert_refused(host.agent_undo("news-bot", stale).await, "changed");
    }
    assert_eq!(t3_tasks(&home).await, [replacement]);
    let changes = host.agent_changes("news-bot").await.unwrap();
    assert_eq!(changes.iter().find(|c| c.id == stale).unwrap().undone, held);
    host.agent_undo("news-bot", add).await.unwrap();
    assert!(t3_tasks(&home).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn rollover_waits_for_the_operator_to_restore_full_access() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    let first = project.open(&created.thread).await.unwrap();
    wait(&first, completed(1)).await;
    first
        .set_permissions(Permissions::Supervised)
        .await
        .unwrap();
    let mut announcements = host.agent_announcements().await.unwrap();
    tell(&first, "fill").await;
    wait(&first, completed(2)).await;
    assert!(
        tokio::time::timeout(Duration::from_secs(2), announcements.recv())
            .await
            .is_err()
    );
    assert_eq!(host.agents().await.unwrap()[0].thread, created.thread);
    assert_eq!(project.threads().await.unwrap().len(), 1);
    first
        .set_permissions(Permissions::FullAccess)
        .await
        .unwrap();
    settle("rollover resumes", async || {
        (host.agents().await.unwrap()[0].generation == 1).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_external_routine_stays_out_of_liquid_but_its_message_keeps_the_task() {
    let (_dir, repo, home) = fixture();
    let (_service, other) = start_service(&home).await;
    let liquid = other.clone().for_liquid();
    let agent = liquid.agent_create(news_bot(&repo)).await.unwrap();
    let project = liquid.project(&repo).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    let next_run = async |host: &remote::Host| host.agents().await.unwrap()[0].next_run_ms;

    let mut sooner = every_hour("External", "Check.");
    sooner.schedule.every_ms = Some(600_000);
    let external = other.agent_routine_add("news-bot", sooner).await.unwrap();
    assert_eq!(next_run(&liquid).await, None);
    owned_routine(&liquid, "own", "Read.").await;
    let own = liquid.agent_routines("news-bot").await.unwrap();
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].id, "own");
    assert_eq!(next_run(&liquid).await, own[0].next_run_ms);
    assert!(next_run(&other).await < next_run(&liquid).await);

    let direct = other.project(&repo).await.unwrap();
    let direct = direct.open(&agent.thread).await.unwrap();
    run_live(&direct, &external.id).await.unwrap();
    let seen = wait(&thread, completed(2)).await;
    let task = external.id.clone();
    let sent = ItemDetail::Routine { task };
    assert!(seen.transcript.iter().any(|item| item.detail == sent));
    let listed = liquid
        .watch_scheduled_tasks()
        .await
        .unwrap()
        .current()
        .tasks;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].automation.id, "own");
    assert_eq!(other.agent_routines("news-bot").await.unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_agent_actions_exclude_foreign_routines_and_restricted_profiles() {
    let (_dir, repo, home) = fixture();
    let (_service, other) = start_service(&home).await;
    let liquid = remote::Host::connect(&home, "liquid")
        .await
        .unwrap()
        .for_liquid();
    let agent = liquid.agent_create(news_bot(&repo)).await.unwrap();
    let project = liquid.project(&repo).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    let own = liquid
        .agent_routine_add(
            "news-bot",
            NewRoutine {
                id: Some("own".into()),
                ..every_hour("Morning", "Check.")
            },
        )
        .await
        .unwrap();
    let foreign = other
        .agent_routine_add("news-bot", every_hour("Morning", "Check."))
        .await
        .unwrap();
    let made = stamp_of(&other, &own.id).await;
    thread
        .set_automation_delivery(&own.id, &made, Delivery::SteerOrStart)
        .await
        .unwrap();
    let shown = thread.automations().await.unwrap().current();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].id, own.id);
    assert_eq!(shown[0].delivery, Some(Delivery::SteerOrStart));
    let unavailable = "This task is unavailable in Liquid.";
    let outside = stamp_of(&other, &foreign.id).await;
    for (id, made, missing) in [
        ("missing", &outside, TASK_CHANGED),
        (&foreign.id, &outside, unavailable),
        (&foreign.id, &made, TASK_CHANGED),
        (&own.id, &outside, TASK_CHANGED),
    ] {
        assert_eq!(
            thread
                .set_automation_enabled(id, made, false)
                .await
                .unwrap_err(),
            missing
        );
        assert_eq!(
            thread
                .set_automation_delivery(id, made, Delivery::SteerOrStart)
                .await
                .unwrap_err(),
            missing
        );
        let run = thread.run_automation_now(id, made).await;
        assert_eq!(run.unwrap_err(), missing);
    }
    let unrelated = project
        .start(start("other", Workspace::Checkout, Permissions::FullAccess))
        .await
        .unwrap();
    wait(&unrelated, completed(1)).await;
    assert_eq!(
        unrelated
            .set_automation_enabled(&own.id, &made, false)
            .await
            .unwrap_err(),
        TASK_CHANGED
    );
    let removed = async |id, made| liquid.agent_routine_remove("news-bot", id, made).await;
    assert_refused(removed(&foreign.id, &outside).await, "did not create");
    assert_eq!(removed(&own.id, &outside).await.unwrap_err(), TASK_CHANGED);
    assert_eq!(other.agent_routines("news-bot").await.unwrap().len(), 2);
    other
        .agent_update(
            "news-bot",
            None,
            None,
            None,
            Some(Permissions::Supervised),
            None,
        )
        .await
        .unwrap();
    let direct = other
        .project(&repo)
        .await
        .unwrap()
        .open(&agent.thread)
        .await
        .unwrap();
    direct
        .set_permissions(Permissions::FullAccess)
        .await
        .unwrap();
    assert_refused(
        thread.send_with("blocked", false, Default::default()).await,
        "new configuration",
    );
    assert_eq!(direct.turns().await.unwrap().len(), 1);
    let store = handoff::store(&home, ".");
    store
        .execute(
            "UPDATE agent_profile SET permissions = ?1",
            [json!("obsolete").to_string()],
        )
        .unwrap();
    assert!(
        thread
            .send_with("blocked", false, Default::default())
            .await
            .is_err()
    );
    assert_eq!(direct.turns().await.unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_a_liquid_agent_leaves_other_clients_tasks_untouched() {
    let (_dir, repo, home) = fixture();
    let (_service, other) = start_service(&home).await;
    let liquid = other.clone().for_liquid();
    let agent = liquid.agent_create(news_bot(&repo)).await.unwrap();
    let thread = liquid
        .project(&repo)
        .await
        .unwrap()
        .open(&agent.thread)
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    liquid
        .agent_routine_add(
            "news-bot",
            NewRoutine {
                id: Some("own".into()),
                ..every_hour("Morning", "Check.")
            },
        )
        .await
        .unwrap();
    let foreign = other
        .agent_routine_add("news-bot", every_hour("Morning", "Check."))
        .await
        .unwrap();
    let saved = t3_tasks(&home)
        .await
        .into_iter()
        .find(|t| t["id"] == foreign.id)
        .unwrap();
    let mut changed = saved.clone();
    changed["title"] = json!("Not ours");
    let store = handoff::store(&home, ".");
    store
        .execute(
            "INSERT INTO agent_change (agent, thread, turn, kind, before, after, created_ms, held)
         SELECT id, thread, 1, ?1, ?2, ?3, 0, 1 FROM agent_profile",
            rusqlite::params![
                json!(AgentChangeKind::RoutineChanged).to_string(),
                saved.to_string(),
                changed.to_string()
            ],
        )
        .unwrap();
    assert!(
        liquid
            .agent_apply("news-bot", store.last_insert_rowid())
            .await
            .is_err()
    );
    liquid.agent_remove("news-bot").await.unwrap();
    let left = t3_tasks(&home).await;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0]["id"], foreign.id);
}

pub(super) async fn owned_routine(host: &remote::Host, id: &str, prompt: &str) {
    host.agent_routine_add(
        "news-bot",
        NewRoutine {
            id: Some(id.into()),
            ..every_hour(id, prompt)
        },
    )
    .await
    .unwrap();
}

pub(super) fn baseline_tasks(home: &Path) -> Vec<serde_json::Value> {
    let saved: String = handoff::store(home, ".")
        .query_row(
            "SELECT seen_routines FROM agent_profile WHERE name = 'news-bot'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    serde_json::from_str(&saved).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_last_owned_deletion_sticks_when_a_foreign_routine_remains() {
    let (_dir, repo, home) = fixture();
    let (service, other) = start_service(&home).await;
    let host = other.clone().for_liquid();
    let agent = host.agent_create(news_bot(&repo)).await.unwrap();
    let thread = host
        .project(&repo)
        .await
        .unwrap()
        .open(&agent.thread)
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    owned_routine(&host, "owned", "Read.").await;
    other
        .agent_routine_add("news-bot", every_hour("Foreign", "Check."))
        .await
        .unwrap();
    let mut task = t3_tasks(&home)
        .await
        .into_iter()
        .find(|t| t["id"] == "owned")
        .unwrap();
    task["prompt"] = json!("Edited while idle.");
    t3_call(&home, "scheduledTasks.upsert", task).await;
    settle("idle edit observed", async || {
        baseline_tasks(&home)
            .iter()
            .any(|task| task["prompt"] == "Edited while idle.")
            .then_some(())
    })
    .await;
    t3_call(&home, "scheduledTasks.delete", json!({"id":"owned"})).await;
    settle("only the foreign routine is still observed", async || {
        let left = baseline_tasks(&home);
        (left.len() == 1 && left[0]["title"] == "Foreign").then_some(())
    })
    .await;
    service.stop().await;
    let (_service, host) = start_service(&home).await;
    let thread = host
        .project(&repo)
        .await
        .unwrap()
        .open(&agent.thread)
        .await
        .unwrap();
    tell(&thread, "hello").await;
    wait(&thread, completed(2)).await;
    assert_eq!(handoff::titles(&host).await, ["Foreign"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_rollback_recreation_survives_restart_apply_and_undo() {
    held_recreation(false, false, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_held_addition_survives_apply_restart_and_undo() {
    held_recreation(true, false, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_held_removal_cannot_delete_a_later_owned_replacement() {
    held_recreation(false, true, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_on_generic_profile_remains_owned_through_rollback_apply_and_undo() {
    held_recreation(false, false, true).await;
    held_recreation(true, false, true).await;
}

async fn held_recreation(added: bool, replace: bool, generic: bool) {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let owner = if generic { host } else { host.for_liquid() };
    let agent = owner.agent_create(news_bot(&repo)).await.unwrap();
    let host = owner.for_liquid();
    let project = host.project(&repo).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    owned_routine(&host, "runner", "wait").await;
    owned_routine(&host, "target", "Read.").await;
    let live = async || {
        t3_tasks(&home)
            .await
            .into_iter()
            .find(|t| t["id"] == "target")
    };
    let mut task = live().await.unwrap();
    if added {
        let other = project
            .start(start("other", Workspace::Checkout, Permissions::FullAccess))
            .await
            .unwrap();
        wait(&other, completed(1)).await;
        task["threadId"] = json!(other.id());
        t3_call(&home, "scheduledTasks.upsert", task.clone()).await;
        settle("the task moved off the agent", async || {
            (baseline_tasks(&home).len() == 1).then_some(())
        })
        .await;
    }
    let before = host.agent_changes("news-bot").await.unwrap().len();
    run_live(&thread, "runner").await.unwrap();
    until_running(&thread).await;
    if added {
        task["threadId"] = json!(thread.id());
        t3_call(&home, "scheduledTasks.upsert", task.clone()).await;
    } else {
        t3_call(&home, "scheduledTasks.delete", json!({"id":"target"})).await;
    }
    thread.stop().await.unwrap();
    let change = change_at(&host, &thread, "news-bot", before).await;
    assert!(change.held);
    assert_eq!(
        change.kind,
        if added {
            AgentChangeKind::RoutineAdded
        } else {
            AgentChangeKind::RoutineRemoved
        }
    );
    if added {
        assert!(live().await.is_none());
        host.agent_apply("news-bot", change.id).await.unwrap();
    }
    let replacement = live().await.unwrap();
    assert_ne!(replacement["createdAt"], task["createdAt"]);
    service.stop().await;
    let (_service, operator) = start_service(&home).await;
    let host = operator.clone().for_liquid();
    let saved = host.agent_changes("news-bot").await.unwrap().remove(before);
    if replace {
        let made = replacement["createdAt"].as_str().unwrap();
        host.agent_routine_remove("news-bot", "target", made)
            .await
            .unwrap();
        owned_routine(&host, "target", "Read.").await;
        let newer = live().await.unwrap();
        assert_ne!(newer["createdAt"], replacement["createdAt"]);
        assert!(host.agent_apply("news-bot", change.id).await.is_err());
        let restricted = Some(Permissions::Supervised);
        operator
            .agent_update("news-bot", None, None, None, restricted, None)
            .await
            .unwrap();
        let untouched = live().await.unwrap();
        host.agent_undo("news-bot", change.id).await.unwrap();
        assert_eq!(live().await.unwrap(), untouched);
        assert!(host.agent_changes("news-bot").await.unwrap()[before].undone);
        assert_eq!(live().await.unwrap()["createdAt"], newer["createdAt"]);
        return;
    }
    let restored = if added { saved.after } else { saved.before };
    let copy: serde_json::Value = serde_json::from_str(&restored.unwrap()).unwrap();
    assert_eq!(copy["createdAt"], replacement["createdAt"]);
    assert!(baseline_tasks(&home).contains(&copy));
    if !added {
        host.agent_apply("news-bot", change.id).await.unwrap();
        assert!(live().await.is_none());
    }
    host.agent_undo("news-bot", change.id).await.unwrap();
    assert_eq!(live().await.is_some(), !added);
    assert_eq!(
        host.agent_routines("news-bot").await.unwrap().len(),
        if added { 1 } else { 2 }
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_foreign_replacement_does_not_block_independent_rollback_or_retry() {
    foreign_replacement(false, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_discard_on_generic_profile_survives_rollback_recovery() {
    foreign_replacement(true, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pending_rollback_retries_after_liquid_discards_its_review_without_full_access() {
    foreign_replacement(true, true).await;
}

async fn foreign_replacement(generic: bool, restricted: bool) {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let operator = host.clone();
    let owner = if generic { host } else { host.for_liquid() };
    let agent = owner.agent_create(news_bot(&repo)).await.unwrap();
    let host = owner.for_liquid();
    let thread = host
        .project(&repo)
        .await
        .unwrap()
        .open(&agent.thread)
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    let original = host.agent_instructions("news-bot").await.unwrap();
    owned_routine(&host, "runner", "rewrite-wait").await;
    owned_routine(&host, "edit", "Keep.").await;
    owned_routine(&host, "target", "Read.").await;
    run_live(&thread, "runner").await.unwrap();
    until_running(&thread).await;
    settle("the routine edited instructions", async || {
        (host.agent_instructions("news-bot").await.unwrap() != original).then_some(())
    })
    .await;
    let tasks = t3_tasks(&home).await;
    let mut edit = tasks.iter().find(|t| t["id"] == "edit").unwrap().clone();
    edit["prompt"] = json!("Unapproved");
    t3_call(&home, "scheduledTasks.upsert", edit).await;
    let target = tasks.iter().find(|t| t["id"] == "target").unwrap();
    t3_call(&home, "scheduledTasks.delete", json!({"id":"target"})).await;
    let mut other = target.clone();
    other["prompt"] = json!("Someone else's task.");
    t3_call(&home, "scheduledTasks.upsert", other).await;
    let live = async || {
        t3_tasks(&home)
            .await
            .into_iter()
            .find(|t| t["id"] == "target")
            .unwrap()
    };
    let foreign = live().await;
    assert_ne!(foreign["createdAt"], target["createdAt"]);
    thread.stop().await.unwrap();
    change_at(&host, &thread, "news-bot", 2).await;
    let changes = host.agent_changes("news-bot").await.unwrap();
    assert!(changes.iter().all(|change| change.held));
    let held = changes
        .iter()
        .find(|c| c.kind == AgentChangeKind::RoutineRemoved)
        .unwrap();
    assert_eq!(host.agent_instructions("news-bot").await.unwrap(), original);
    assert!(
        t3_tasks(&home)
            .await
            .iter()
            .any(|t| t["id"] == "edit" && t["prompt"] == "Keep.")
    );
    assert_eq!(live().await, foreign);
    assert!(host.agent_apply("news-bot", held.id).await.is_err());
    if restricted {
        let mode = Some(Permissions::Supervised);
        let update = operator.agent_update("news-bot", None, None, None, mode, None);
        update.await.unwrap();
    }
    if generic {
        let lowered = live().await;
        assert_eq!(lowered["createdAt"], foreign["createdAt"]);
        assert_eq!(lowered["prompt"], foreign["prompt"]);
        host.agent_undo("news-bot", held.id).await.unwrap();
        assert_eq!(live().await, lowered);
    }
    service.stop().await;
    delete_task_in_t3(&home, "target").await;
    let (_service, host) = start_service(&home).await;
    let host = host.for_liquid();
    settle("only the failed restoration retries", async || {
        (host.agent_routines("news-bot").await.ok()?.len() == 3).then_some(())
    })
    .await;
    let changes = host.agent_changes("news-bot").await.unwrap();
    assert_eq!(changes.len(), 3);
    if generic {
        let closed = changes.iter().find(|change| change.id == held.id).unwrap();
        assert!(closed.held && closed.undone);
        let discarded = meta_harness_core::AgentChangeOutcome::Discarded;
        assert_eq!(closed.outcome, Some(discarded));
        let mode = if restricted {
            "approval-required"
        } else {
            "full-access"
        };
        assert_eq!(live().await["runtimeMode"], mode);
        assert!(host.agent_apply("news-bot", held.id).await.is_err());
    } else {
        host.agent_apply("news-bot", held.id).await.unwrap();
    }
}

async fn delete_task_in_t3(home: &Path, id: &str) {
    let t3 = support::host(&home.join("t3")).await;
    t3_call(home, "scheduledTasks.delete", json!({"id":id})).await;
    t3.shutdown().await;
}
