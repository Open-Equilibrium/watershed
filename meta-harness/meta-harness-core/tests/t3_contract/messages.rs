use super::*;
use meta_harness_core::{AttachmentKind, Outgoing, ReviewComment, ThreadReference};
use serde_json::Value;
const PIXEL: &[u8] = b"\x89PNG\r\n\x1a\nattachment";

fn stored_under(home: &Path, file: &str) -> bool {
    let mut pending = vec![home.to_path_buf()];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.file_name().is_some_and(|name| name == file) {
                return true;
            }
        }
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_keeps_its_attachments_comments_and_threads() {
    let (_dir, ref repo, ref home, _service, ref host) = served_repo().await;
    let project = host.project(repo).await.unwrap();
    let attachment = host
        .upload_attachment(AttachmentKind::Image, "pixel.png", "image/png", PIXEL)
        .await
        .unwrap();
    assert_eq!(attachment.kind, AttachmentKind::Image);
    assert_eq!(attachment.size_bytes, PIXEL.len() as u64);
    assert!(
        stored_under(home, &format!("{}.png", attachment.id)),
        "T3 keeps the upload in its attachment store"
    );

    let mut start = start("Read the picture", worktree(), Permissions::FullAccess);
    start.outgoing.attachments = vec![attachment.clone()];
    let thread = project.start(start).await.unwrap();
    wait(&thread, completed(1)).await;
    let record = thread.record().await.unwrap();
    let own = user_message(&record, "Read the picture")["attachments"][0]["id"]
        .as_str()
        .unwrap();
    assert_ne!(own, attachment.id);
    for id in [attachment.id.as_str(), own] {
        host.discard_attachment(id).await.unwrap();
    }
    assert!(!stored_under(home, &format!("{}.png", attachment.id)));
    assert!(
        stored_under(home, &format!("{own}.png")),
        "the thread keeps its own copy of a discarded upload"
    );
    let comment = ReviewComment {
        section_id: "turn:1".into(),
        section_title: "Turn 1".into(),
        file_path: "src/app.rs".into(),
        start_index: 2,
        end_index: 3,
        range_label: "+3 to +4".into(),
        text: "Rename this.".into(),
        diff: "+let a = 1;\n+let b = 2;".into(),
        fence_language: Some("diff".into()),
    };
    thread
        .send_with(
            "Please fix it",
            false,
            Outgoing {
                review_comments: vec![comment.clone()],
                threads: vec![ThreadReference {
                    environment: host.environment_id().await.unwrap(),
                    thread: thread.id().to_owned(),
                    title: "Side chat".into(),
                }],
                ..Outgoing::default()
            },
        )
        .await
        .unwrap();
    wait(&thread, completed(2)).await;

    let record = thread.record().await.unwrap();
    let message = user_message(&record, "Please fix it");
    let records = message["context"]["records"].as_array().unwrap();
    assert_eq!(records.len(), 2);
    let find = |kind: &str| records.iter().find(|r| r["kind"] == kind).unwrap();
    assert_eq!(find("thread")["threadId"], thread.id());
    let review = find("review-comment");
    assert_eq!(review["diff"], comment.diff);
    assert_eq!(review["text"], comment.text);
    for record in [find("thread"), review] {
        let kind = record["kind"].as_str().unwrap();
        let id = record["contextId"].as_str().unwrap();
        assert!(
            message["text"]
                .as_str()
                .unwrap()
                .contains(&format!("(t3-context://v1/{kind}/{id})"))
        );
    }

    let long = ReviewComment {
        text: "Rename this. ".repeat(2_000),
        diff: "+let a = 1;\n".repeat(4_000),
        ..comment
    };
    let again = "Please fix that too";
    let outgoing = Outgoing {
        review_comments: vec![long],
        send_id: Some(format!("msg-{}", "a1".repeat(12))),
        ..Outgoing::default()
    };
    for _ in 1..=2 {
        let outgoing = outgoing.clone();
        thread.send_with(again, false, outgoing).await.unwrap();
    }
    wait(&thread, completed(3)).await;
    let record = thread.record().await.unwrap();
    assert_eq!(record["runs"].as_array().unwrap().len(), 3);
    let message = user_message(&record, "Please fix that too");
    assert_eq!(message["context"]["records"][0]["kind"], "review-comment");
    assert_eq!(message["context"]["records"].as_array().unwrap().len(), 1);
}

fn user_message<'a>(record: &'a Value, prompt: &str) -> &'a Value {
    record["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["text"].as_str().is_some_and(|t| t.contains(prompt)))
        .expect("T3 stores the message")
}
