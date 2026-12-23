use super::*;
use meta_harness_core::{AttachmentKind, Outgoing, QueuedSource};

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
