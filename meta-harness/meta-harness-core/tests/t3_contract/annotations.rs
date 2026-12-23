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
async fn a_message_keeps_its_attachments_and_annotations() {
    let (_dir, repo, home) = fixture();
    let (_, host) = &start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let attachment = host
        .upload_attachment(AttachmentKind::Image, "pixel.png", "image/png", PIXEL)
        .await
        .unwrap();
    assert_eq!(attachment.kind, AttachmentKind::Image);
    assert_eq!(attachment.size_bytes, PIXEL.len() as u64);
    assert!(
        stored_under(&home, &format!("{}.png", attachment.id)),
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
    assert!(!stored_under(&home, &format!("{}.png", attachment.id)));
    assert!(
        stored_under(&home, &format!("{own}.png")),
        "the thread keeps its own copy of a discarded upload"
    );
    let shot = host
        .upload_attachment(AttachmentKind::Image, "pixel.png", "image/png", PIXEL)
        .await
        .unwrap();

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
    let annotation = serde_json::from_value(json!({
        "pageUrl":"http://localhost:3000/pricing","pageTitle":"Pricing","comment":"Make this larger",
        "elements":[{"id":"element-1","selector":"main > button","tagName":"BUTTON",
            "htmlPreview":"<button>Start</button>","styles":"font-size: 16px",
            "rect":{"x":10,"y":20,"width":80,"height":32}}],
        "regionCount":1,"strokeCount":2,"screenshot":"pixel.png",
        "styleChanges":[
            {"targetId":"element-1","selector":"main > button","property":"font-size","previousValue":"16px","value":"20px"},
            {"targetId":"element-1","property":"gap","previousValue":"","value":"8px"}
        ]
    })).unwrap();
    let bare = serde_json::from_value(json!({
        "pageUrl":"http://localhost:3000/pricing","comment":"","elements":[],
        "regionCount":0,"strokeCount":0,"styleChanges":[]
    }))
    .unwrap();
    thread
        .send_with(
            "Please fix it",
            false,
            Outgoing {
                review_comments: vec![comment.clone()],
                preview_annotations: vec![annotation, bare],
                attachments: vec![shot.clone()],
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
    assert_eq!(records.len(), 5);
    let find = |kind: &str| records.iter().find(|r| r["kind"] == kind).unwrap();
    assert_eq!(find("thread")["threadId"], thread.id());
    let image = find("image");
    let stored = find("preview-annotation");
    assert_eq!(
        records
            .iter()
            .filter(|r| r["kind"] == "preview-annotation")
            .count(),
        2
    );
    assert_eq!(message["attachments"][0]["id"], image["attachmentId"]);
    assert_eq!(image["name"], shot.name);
    assert_eq!(stored["screenshotContextId"], image["contextId"]);
    assert_eq!(
        stored["styleChanges"],
        json!(["font-size: 16px → 20px", "gap: (unset) → 8px"])
    );
    let review = find("review-comment");
    assert_eq!(review["diff"], comment.diff);
    assert_eq!(review["text"], comment.text);
    for record in [stored, review] {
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
    thread
        .send_with(
            "Please fix that too",
            false,
            Outgoing {
                review_comments: vec![long],
                ..Outgoing::default()
            },
        )
        .await
        .unwrap();
    wait(&thread, completed(3)).await;
    let record = thread.record().await.unwrap();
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
