use super::*;

async fn change_at(host: &remote::Host, key: &str, index: usize) -> AgentChange {
    settle(host, "the agent's change is noticed", |host| async move {
        host.agent_changes(key).await.unwrap().get(index).cloned()
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_persistent_agent_moves_to_a_fresh_thread_with_its_routines_when_its_context_fills() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let created = host
        .agent_create(NewAgent {
            name: Some("news-bot".to_owned()),
            root: repo.to_string_lossy().into_owned(),
            model: start("", Workspace::Checkout, Permissions::FullAccess).model,
            permissions: Permissions::FullAccess,
            instructions: "Keep the news page current.".to_owned(),
            request: None,
            thread: None,
        })
        .await
        .unwrap();
    let project = host.project(&repo).await.unwrap();
    let first = project.open(&created.thread).await.unwrap();
    wait(&first, completed(1)).await;
    let routine = host
        .agent_routine_add("news-bot", every_hour("Morning", "Check the feeds."))
        .await
        .unwrap();

    first.send("fill", false).await.unwrap();
    let moved = settle(&host, "the agent moves on", |host| async move {
        let agents = host.agents().await.unwrap();
        (agents[0].generation == 1 && agents[0].previous.is_none()).then(|| agents[0].clone())
    })
    .await;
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
async fn a_rollover_is_announced_once_the_agent_has_its_fresh_thread() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let created = host
        .agent_create(NewAgent {
            name: Some("news-bot".to_owned()),
            root: repo.to_string_lossy().into_owned(),
            model: start("", Workspace::Checkout, Permissions::FullAccess).model,
            permissions: Permissions::FullAccess,
            instructions: "Keep the news page current.".to_owned(),
            request: None,
            thread: None,
        })
        .await
        .unwrap();
    let project = host.project(&repo).await.unwrap();
    let first = project.open(&created.thread).await.unwrap();
    wait(&first, completed(1)).await;
    let mut announcements = host.agent_announcements().await.unwrap();

    first.send("fill", false).await.unwrap();
    let moved = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            announcements
                .recv()
                .await
                .expect("the announcement stream stays open");
            let agents = host.agents().await.unwrap();
            if agents[0].generation == 1 {
                return agents[0].clone();
            }
        }
    })
    .await
    .expect("the rollover is announced once the agent has its fresh thread");
    assert_ne!(moved.thread, created.thread);
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_made_by_chat_names_itself_logs_its_changes_and_answers_a_mention() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let model = start("", Workspace::Checkout, Permissions::FullAccess).model;
    let created = host
        .agent_create(NewAgent {
            name: None,
            root: repo.to_string_lossy().into_owned(),
            model,
            permissions: Permissions::FullAccess,
            instructions: String::new(),
            request: Some("instruct".to_owned()),
            thread: None,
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
    let named = settle(
        &host,
        "the agent names itself after its first turn",
        |host| async move {
            host.agents()
                .await
                .unwrap()
                .into_iter()
                .next()
                .filter(|a| a.named)
        },
    )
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
    host.agent_undo(&key, changes[1].id).await.unwrap();
    assert_eq!(host.agent_instructions(&key).await.unwrap(), "");
    assert!(host.agent_undo(&key, changes[1].id).await.is_err());
    let after = host.agent_changes(&key).await.unwrap();
    assert_eq!(after.len(), 2, "the person's changes are not the agent's");
    assert!(after[1].undone);

    thread.run_automation_now(&routine.id).await.unwrap();
    wait(&thread, completed(2)).await;
    let held = change_at(&host, &key, 2).await;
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
    let watched = key.clone();
    settle(
        &host,
        "the stopped routine run rewrites the instructions first",
        move |host| {
            let key = watched.clone();
            async move {
                (host.agent_instructions(&key).await.unwrap()
                    == "# news-bot\n\nRead the feeds three times.\n")
                    .then_some(())
            }
        },
    )
    .await;
    thread.stop().await.unwrap();
    let aborted = change_at(&host, &key, 3).await;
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
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_rename_applies_only_to_the_name_it_was_made_against() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let created = host
        .agent_create(NewAgent {
            name: Some("news-bot".to_owned()),
            root: repo.to_string_lossy().into_owned(),
            model: start("", Workspace::Checkout, Permissions::FullAccess).model,
            permissions: Permissions::FullAccess,
            instructions: "Keep the news page current.".to_owned(),
            request: None,
            thread: None,
        })
        .await
        .unwrap();
    let project = host.project(&repo).await.unwrap();
    let thread = project.open(&created.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    let routine = host
        .agent_routine_add("news-bot", every_hour("Rename", "rename"))
        .await
        .unwrap();

    thread.run_automation_now(&routine.id).await.unwrap();
    let stale = settle(&host, "the held rename waits", |host| async move {
        host.agent_changes("news-bot")
            .await
            .unwrap()
            .into_iter()
            .find(|c| c.kind == AgentChangeKind::Name && c.held)
    })
    .await;
    host.agent_update("news-bot", Some("news-room".to_owned()), None, None, None)
        .await
        .unwrap();
    assert!(
        host.agent_apply("news-bot", stale.id).await.is_err(),
        "a held rename does not overwrite a newer rename"
    );
    assert_eq!(host.agents().await.unwrap()[0].title, "news-room");

    thread.run_automation_now(&routine.id).await.unwrap();
    let stale = stale.id;
    let current = settle(&host, "the next rename waits", move |host| async move {
        host.agent_changes("news-bot")
            .await
            .unwrap()
            .into_iter()
            .find(|c| c.kind == AgentChangeKind::Name && c.held && c.id > stale)
    })
    .await;
    host.agent_apply("news-bot", current.id).await.unwrap();
    assert_eq!(host.agents().await.unwrap()[0].title, "news-desk");
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_renamed_agent_is_announced_on_its_thread() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    host.agent_create(NewAgent {
        name: Some("news-bot".to_owned()),
        root: repo.to_string_lossy().into_owned(),
        model: start("", Workspace::Checkout, Permissions::FullAccess).model,
        permissions: Permissions::FullAccess,
        instructions: "Keep the news page current.".to_owned(),
        request: None,
        thread: None,
    })
    .await
    .unwrap();
    let project = host.project(&repo).await.unwrap();
    let agent = host.agents().await.unwrap().into_iter().next().unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    let (_, mut events) = thread.subscribe().await.unwrap();
    host.agent_update("news-bot", Some("Avalon".to_owned()), None, None, None)
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(60), async {
        while let Some(event) = events.recv().await {
            if matches!(event.event, meta_harness_core::AgentEvent::AgentChanged) {
                return;
            }
        }
    })
    .await
    .expect("the agent's change is announced on its thread");
    assert_eq!(host.agents().await.unwrap()[0].title, "Avalon");
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_renamed_agent_rolls_over_to_a_thread_under_its_display_name() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let created = host
        .agent_create(NewAgent {
            name: Some("news-bot".to_owned()),
            root: repo.to_string_lossy().into_owned(),
            model: start("", Workspace::Checkout, Permissions::FullAccess).model,
            permissions: Permissions::FullAccess,
            instructions: "Keep the news page current.".to_owned(),
            request: None,
            thread: None,
        })
        .await
        .unwrap();
    host.agent_update("news-bot", Some("Avalon".to_owned()), None, None, None)
        .await
        .unwrap();
    let project = host.project(&repo).await.unwrap();
    let first = project.open(&created.thread).await.unwrap();
    wait(&first, completed(1)).await;
    first.send("fill", false).await.unwrap();
    let moved = settle(&host, "the agent moves on", |host| async move {
        let agents = host.agents().await.unwrap();
        (agents[0].generation == 1 && agents[0].previous.is_none()).then(|| agents[0].clone())
    })
    .await;
    let rollover = settle(&project, "the rollover thread is listed", |project| {
        let thread = moved.thread.clone();
        async move {
            project
                .threads()
                .await
                .unwrap()
                .into_iter()
                .find(|listed| listed.id == thread)
        }
    })
    .await;
    assert_eq!(rollover.title, "Avalon");
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_that_changes_nothing_is_not_announced_on_its_thread() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    host.agent_create(NewAgent {
        name: Some("news-bot".to_owned()),
        root: repo.to_string_lossy().into_owned(),
        model: start("", Workspace::Checkout, Permissions::FullAccess).model,
        permissions: Permissions::FullAccess,
        instructions: "Keep the news page current.".to_owned(),
        request: None,
        thread: None,
    })
    .await
    .unwrap();
    let project = host.project(&repo).await.unwrap();
    let agent = host.agents().await.unwrap().into_iter().next().unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    let (_, mut events) = thread.subscribe().await.unwrap();
    host.agent_update("news-bot", None, None, None, None)
        .await
        .unwrap();
    host.agent_update("news-bot", Some("Avalon".to_owned()), None, None, None)
        .await
        .unwrap();
    let announced = |event: &meta_harness_core::ThreadEvent| {
        matches!(event.event, meta_harness_core::AgentEvent::AgentChanged)
    };
    tokio::time::timeout(Duration::from_secs(60), async {
        while let Some(event) = events.recv().await {
            if announced(&event) {
                return;
            }
        }
    })
    .await
    .expect("the rename is announced on its thread");
    let repeated = tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(event) = events.recv().await {
            if announced(&event) {
                return;
            }
        }
    })
    .await;
    assert!(
        repeated.is_err(),
        "the update that changed nothing is not announced"
    );
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_with_an_invalid_icon_changes_neither_the_name_nor_the_heading() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    host.agent_create(NewAgent {
        name: Some("news-bot".to_owned()),
        root: repo.to_string_lossy().into_owned(),
        model: start("", Workspace::Checkout, Permissions::FullAccess).model,
        permissions: Permissions::FullAccess,
        instructions: "Keep the news page current.".to_owned(),
        request: None,
        thread: None,
    })
    .await
    .unwrap();
    let before = host.agent_instructions("news-bot").await.unwrap();

    let rejected = host
        .agent_update(
            "news-bot",
            Some("Avalon".to_owned()),
            Some("x".repeat(201)),
            None,
            None,
        )
        .await;

    assert!(rejected.is_err(), "the icon is refused");
    assert_eq!(host.agents().await.unwrap()[0].title, "news-bot");
    assert_eq!(host.agent_instructions("news-bot").await.unwrap(), before);
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_created_and_a_removed_agent_are_announced_to_the_host() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let mut announcements = host.agent_announcements().await.unwrap();
    host.agent_create(NewAgent {
        name: Some("news-bot".to_owned()),
        root: repo.to_string_lossy().into_owned(),
        model: start("", Workspace::Checkout, Permissions::FullAccess).model,
        permissions: Permissions::FullAccess,
        instructions: "Keep the news page current.".to_owned(),
        request: None,
        thread: None,
    })
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(60), announcements.recv())
        .await
        .expect("the created agent is announced")
        .expect("the announcement stream stays open");
    host.agent_remove("news-bot").await.unwrap();
    tokio::time::timeout(Duration::from_secs(60), announcements.recv())
        .await
        .expect("the removed agent is announced")
        .expect("the announcement stream stays open");
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_model_the_host_does_not_configure_is_refused_on_create_and_on_update() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let configured = start("", Workspace::Checkout, Permissions::FullAccess).model;
    let mut unconfigured = configured.clone();
    unconfigured.instance = "no-such-instance".to_owned();
    let new_agent = |model: ModelChoice| NewAgent {
        name: Some("news-bot".to_owned()),
        root: repo.to_string_lossy().into_owned(),
        model,
        permissions: Permissions::FullAccess,
        instructions: "Keep the news page current.".to_owned(),
        request: None,
        thread: None,
    };
    assert!(
        host.agent_create(new_agent(unconfigured.clone()))
            .await
            .is_err(),
        "the unconfigured model is refused on create"
    );
    assert!(host.agents().await.unwrap().is_empty());
    host.agent_create(new_agent(configured.clone()))
        .await
        .unwrap();
    assert!(
        host.agent_update("news-bot", None, None, Some(unconfigured), None)
            .await
            .is_err(),
        "the unconfigured model is refused on update"
    );
    assert_eq!(host.agents().await.unwrap()[0].model, configured);
    service.stop().await;
}
