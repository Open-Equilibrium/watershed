use super::*;
use meta_harness_core::{
    AttachmentKind, Outgoing, PreviewAnnotation, PreviewElement, PreviewRect, PreviewStyleChange,
    ReviewComment,
};
use serde_json::Value;

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_annotation_rides_the_message_with_a_review_comment_as_t3_stores_both() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start("Read the page", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    let shot = host
        .upload_attachment(
            AttachmentKind::Image,
            "pixel.png",
            "image/png",
            b"\x89PNG\r\n\x1a\nattachment",
        )
        .await
        .unwrap();

    let comment = ReviewComment {
        section_id: "turn:1".to_owned(),
        section_title: "Turn 1".to_owned(),
        file_path: "src/app.rs".to_owned(),
        start_index: 2,
        end_index: 3,
        range_label: "+3 to +4".to_owned(),
        text: "Rename this.".to_owned(),
        diff: "+let a = 1;\n+let b = 2;".to_owned(),
        fence_language: Some("diff".to_owned()),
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
        style_changes: vec![PreviewStyleChange {
            target_id: "element-1".to_owned(),
            selector: Some("main > button".to_owned()),
            property: "font-size".to_owned(),
            previous_value: "16px".to_owned(),
            value: "20px".to_owned(),
        }],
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
                review_comments: vec![comment],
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
    assert_eq!(stored["styleChanges"], json!(["font-size: 16px → 20px"]));
    assert_eq!(stored["styleChangeDetails"][0]["selector"], "main > button");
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
    let review_reference = format!(
        "(t3-context://v1/review-comment/{})",
        records
            .iter()
            .find(|r| r["kind"] == "review-comment")
            .expect("T3 keeps the review comment")["contextId"]
            .as_str()
            .unwrap()
    );
    let text = message["text"].as_str().unwrap();
    assert!(
        text.contains(&annotation_reference),
        "the message text carries the preview annotation reference T3 resolves"
    );
    assert!(text.contains(&review_reference));
    service.stop().await;
}
