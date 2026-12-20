use super::*;
use meta_harness_core::{
    AttachmentKind, Outgoing, PreviewAnnotation, PreviewElement, PreviewRect, PreviewStyleChange,
    ReviewComment,
};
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
async fn a_preview_annotation_rides_the_message_with_a_review_comment_as_t3_stores_both() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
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
    start.outgoing.attachments = vec![attachment];
    let thread = project.start(start).await.unwrap();
    wait(&thread, completed(1)).await;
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
    let annotation = PreviewAnnotation {
        page_url: "http://localhost:3000/pricing".to_owned(),
        page_title: Some("Pricing".to_owned()),
        comment: "Make this larger".to_owned(),
        elements: vec![PreviewElement {
            id: "element-1".to_owned(),
            selector: Some("main > button".to_owned()),
            tag_name: "BUTTON".to_owned(),
            html_preview: "<button>Start</button>".to_owned(),
            styles: "font-size: 16px".to_owned(),
            rect: PreviewRect {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 32.0,
            },
        }],
        region_count: 1,
        stroke_count: 2,
        screenshot: Some("pixel.png".to_owned()),
        style_changes: vec![
            PreviewStyleChange {
                target_id: "element-1".to_owned(),
                selector: Some("main > button".to_owned()),
                property: "font-size".to_owned(),
                previous_value: "16px".to_owned(),
                value: "20px".to_owned(),
            },
            PreviewStyleChange {
                target_id: "element-1".into(),
                selector: None,
                property: "gap".into(),
                previous_value: String::new(),
                value: "8px".into(),
            },
        ],
    };
    let bare = PreviewAnnotation {
        page_url: "http://localhost:3000/pricing".to_owned(),
        page_title: None,
        comment: String::new(),
        elements: Vec::new(),
        region_count: 0,
        stroke_count: 0,
        screenshot: None,
        style_changes: Vec::new(),
    };
    thread
        .send_with(
            "Please fix it",
            false,
            Outgoing {
                review_comments: vec![comment.clone()],
                preview_annotations: vec![annotation, bare],
                attachments: vec![shot.clone()],
            },
        )
        .await
        .unwrap();
    wait(&thread, completed(2)).await;

    let record = thread.record().await.unwrap();
    let message = record["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| {
            m["text"]
                .as_str()
                .is_some_and(|t| t.contains("Please fix it"))
        })
        .expect("T3 stores the message");
    let records = message["context"]["records"].as_array().unwrap();
    assert_eq!(
        records.len(),
        4,
        "T3 keeps the review comment, both preview annotations and the screenshot's image record with the message"
    );
    let annotations: Vec<&Value> = records
        .iter()
        .filter(|r| r["kind"] == "preview-annotation")
        .collect();
    let bare_record = annotations[1];
    assert_eq!(bare_record["label"], "Preview annotation");
    assert_eq!(bare_record["pageTitle"], Value::Null);
    assert_eq!(bare_record["targetSummary"], "");
    assert!(bare_record.get("elements").is_none());
    let stored = annotations[0];
    let image = records
        .iter()
        .find(|r| r["kind"] == "image")
        .expect("T3 keeps the screenshot's image record");
    assert_eq!(
        message["attachments"][0]["id"], image["attachmentId"],
        "T3 rebinds the image record to the attachment it stores with the message"
    );
    assert_eq!(image["name"], json!(shot.name));
    assert_eq!(stored["screenshotContextId"], image["contextId"]);
    assert_eq!(stored["label"], "Make this larger");
    assert_eq!(stored["pageUrl"], "http://localhost:3000/pricing");
    assert_eq!(stored["pageTitle"], "Pricing");
    assert_eq!(stored["comment"], "Make this larger");
    assert_eq!(
        stored["targetSummary"],
        "1 selected element, 1 marked region, 2 drawings"
    );
    assert_eq!(
        (&stored["regionCount"], &stored["strokeCount"]),
        (&json!(1), &json!(2))
    );
    assert_eq!(
        stored["styleChanges"],
        json!(["font-size: 16px → 20px", "gap: (unset) → 8px"])
    );
    assert_eq!(
        stored["styleChangeDetails"][0],
        json!({
            "targetId":"element-1","selector":"main > button","property":"font-size","previousValue":"16px","value":"20px"
        })
    );
    assert_eq!(stored["styleChangeDetails"][1]["selector"], Value::Null);
    assert_eq!(stored["elementIds"], json!(["element-1"]));
    assert_eq!(stored["elements"][0]["tagName"], "button");
    assert_eq!(stored["elements"][0]["selector"], "main > button");
    assert_eq!(
        stored["elements"][0]["pageUrl"],
        "http://localhost:3000/pricing"
    );
    let annotation_reference = format!(
        "[Make this larger](t3-context://v1/preview-annotation/{})",
        stored["contextId"].as_str().unwrap()
    );
    assert!(
        message["text"]
            .as_str()
            .unwrap()
            .contains(&annotation_reference)
    );
    let stored = records
        .iter()
        .find(|r| r["kind"] == "review-comment")
        .unwrap();
    assert_eq!(stored["label"], "app.rs +3 to +4");
    assert_eq!(stored["filePath"], "src/app.rs");
    assert_eq!(stored["startIndex"], 2);
    assert_eq!(stored["endIndex"], 3);
    assert_eq!(stored["diff"], comment.diff);
    assert_eq!(stored["text"], comment.text);
    assert_eq!(stored["fenceLanguage"], "diff");
    let reference = format!(
        "(t3-context://v1/review-comment/{})",
        stored["contextId"].as_str().unwrap()
    );
    assert!(
        message["text"].as_str().unwrap().contains(&reference),
        "the message text carries the reference T3 resolves"
    );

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
    let message = record["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| {
            m["text"]
                .as_str()
                .is_some_and(|t| t.contains("Please fix that too"))
        })
        .unwrap();
    assert_eq!(message["context"]["records"][0]["kind"], "review-comment");
    assert_eq!(message["context"]["records"].as_array().unwrap().len(), 1);
    service.stop().await;
}
