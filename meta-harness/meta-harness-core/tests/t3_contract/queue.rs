use super::*;
use meta_harness_core::{AttachmentKind, Outgoing, QueuedSource, Revertible};

#[tokio::test(flavor = "multi_thread")]
async fn queued_messages_show_their_files_and_can_be_reordered() {
    let (_dir, repo, home) = fixture();
    let (_, host) = &start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let waiting = start("wait", Workspace::Checkout, Permissions::FullAccess);
    let thread = project.start(waiting).await.unwrap();
    until_running(&thread).await;
    let bytes = b"\x89PNG\r\n\x1a\nqueued";
    let image = host
        .upload_attachment(AttachmentKind::Image, "queued.png", "image/png", bytes)
        .await
        .unwrap();
    let with_image = Outgoing {
        attachments: vec![image],
        ..Outgoing::default()
    };
    thread.send_with("first", false, with_image).await.unwrap();
    tell(&thread, "second").await;
    tell(&thread, "third").await;

    let shown = wait(&thread, |s| {
        s.turns.iter().filter(|turn| turn.queued.is_some()).count() == 3
    })
    .await;
    let first = shown.turns.iter().find(|turn| turn.prompt == "first");
    let queued = first.unwrap().queued.as_ref().unwrap();
    assert_eq!(queued.source, QueuedSource::User);
    assert_eq!(queued.files.len(), 1);
    assert_eq!(queued.files[0].name, "queued.png");
    assert!(!queued.has_context);

    let number = |prompt: &str| {
        let turn = shown.turns.iter().find(|turn| turn.prompt == prompt);
        turn.unwrap().number
    };
    let order = async |expected: [&str; 3]| {
        wait(&thread, |s| {
            let prompts = s.turns.iter().filter(|turn| turn.queued.is_some());
            prompts.map(|turn| turn.prompt.as_str()).eq(expected)
        })
        .await;
    };
    order(["first", "second", "third"]).await;
    let (first, third) = (number("first"), number("third"));
    thread.move_queued(third, Some(first)).await.unwrap();
    order(["third", "first", "second"]).await;
    thread.move_queued(third, None).await.unwrap();
    order(["first", "second", "third"]).await;
    thread.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_left_the_queue_does_not_stop_the_next_turn_from_being_reverted() {
    let (_dir, repo, home) = fixture();
    let (_, host) = &start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let first = start("append first", worktree(), Permissions::FullAccess);
    let thread = project.start(first).await.unwrap();
    wait(&thread, completed(1)).await;
    let file = thread.worktree().await.unwrap().unwrap();
    let file = file.join("contract.txt");

    tell(&thread, "wait").await;
    until_running(&thread).await;
    let queued = async |prompt: &str| {
        tell(&thread, prompt).await;
        let shown = wait(&thread, |s| {
            s.turns.iter().any(|turn| turn.queued.is_some())
        })
        .await;
        let turn = shown.turns.into_iter().find(|turn| turn.queued.is_some());
        turn.unwrap().number
    };
    let withdrawn = queued("withdrawn").await;
    thread.cancel_queued(withdrawn).await.unwrap();
    wait(&thread, |s| {
        s.turns.iter().all(|turn| turn.queued.is_none())
    })
    .await;
    let sent_now = queued("append sent now").await;
    thread.send_queued_now(sent_now).await.unwrap();
    wait(&thread, |s| {
        s.turns.iter().all(|turn| turn.queued.is_none())
    })
    .await;
    wait(&thread, |s| {
        let joined = s.turns.iter().find(|turn| turn.number == 2);
        joined.is_some_and(|turn| turn.checkpoint)
    })
    .await;
    let record = thread.record().await.unwrap();
    for number in [withdrawn, sent_now] {
        let runs = record["runs"].as_array().unwrap().iter();
        let run = runs.clone().find(|run| run["ordinal"] == number).unwrap();
        assert_eq!(
            (&run["status"], &run["startedAt"]),
            (&json!("cancelled"), &json!(null))
        );
    }

    let kept = std::fs::read_to_string(&file).unwrap();
    tell(&thread, "append last").await;
    let shown = wait(&thread, |s| {
        let last = s.turns.iter().find(|turn| turn.prompt == "append last");
        last.is_some_and(|turn| turn.status == TurnStatus::Completed && turn.checkpoint)
    })
    .await;
    let last = shown.turns.iter().find(|turn| turn.prompt == "append last");
    let last = last.unwrap();
    assert_eq!(last.revertible, Some(Revertible::Files));
    assert_eq!(
        thread.revert(last.number, true).await.unwrap(),
        "append last"
    );
    settle("reverted", async || {
        (std::fs::read_to_string(&file).unwrap() == kept).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn queued_assignment_keeps_its_model_across_reconnect_and_manual_selection() {
    let (_dir, repo, home) = fixture();
    let mut config = service_config(&home);
    config.acp_agents[0].args.push("--models".into());
    config.acp_agents[0]
        .models
        .extend(["manual".into(), "assigned".into()]);
    let (_service, host) = start_with(config, &home).await;
    let project = host.project(&repo).await.unwrap();
    let waiting = start("paragraphs 1", Workspace::Checkout, Permissions::FullAccess);
    let thread = project.start(waiting).await.unwrap();
    until_running(&thread).await;
    let mut assignment = model();
    assignment.model = "assigned".into();
    let outgoing = Outgoing {
        model: Some(Box::new(assignment)),
        ..Default::default()
    };
    thread
        .send_with("append current-model", false, outgoing)
        .await
        .unwrap();
    wait(&thread, |s| s.turns.iter().any(|t| t.queued.is_some())).await;
    let id = thread.id().to_owned();
    drop(thread);
    drop(project);
    drop(host);
    let reconnected = remote::Host::connect(&home, "reconnected").await.unwrap();
    let project = reconnected.project(&repo).await.unwrap();
    let thread = project.open(&id).await.unwrap();
    let mut manual = model();
    manual.model = "manual".into();
    thread.set_model(&manual).await.unwrap();
    settle("manual selection", async || {
        (thread.model().await.unwrap() == Some(manual.clone())).then_some(())
    })
    .await;
    std::fs::write(repo.join(".git/seen-1"), "").unwrap();
    let result = wait(&thread, |s| {
        s.turns.get(1).is_some_and(|t| t.ended_ms.is_some())
    })
    .await;
    assert_eq!(
        std::fs::read_to_string(repo.join("contract.txt"))
            .unwrap()
            .trim(),
        "assigned"
    );
    assert_eq!(result.turns[1].status, TurnStatus::Completed);
}
