use crate::{
    Attachment, AttachmentKind, Outgoing, PreviewAnnotation, PreviewElement, ReviewComment,
    ThreadReference, composer,
};

fn element(id: usize, html: &str) -> PreviewElement {
    serde_json::from_value(serde_json::json!({"id":format!("element-{id}"),"selector":"main > div",
        "tagName":"DIV","htmlPreview":html,"styles":html,"rect":{"x":0,"y":0,"width":1,"height":1}})).unwrap()
}

fn annotation(comment: &str, elements: Vec<PreviewElement>) -> PreviewAnnotation {
    PreviewAnnotation {
        page_url: "http://localhost:3000/".to_owned(),
        page_title: None,
        comment: comment.to_owned(),
        elements,
        region_count: 0,
        stroke_count: 0,
        screenshot: None,
        style_changes: Vec::new(),
    }
}

#[test]
fn a_screenshot_binds_only_to_one_matching_image() {
    let shot = Attachment {
        kind: AttachmentKind::Image,
        id: "upload".into(),
        name: "a.png".into(),
        mime_type: "image/png".into(),
        size_bytes: 42,
    };
    let pictured = PreviewAnnotation {
        screenshot: Some(shot.name.clone()),
        ..annotation("Move", vec![])
    };
    for count in 0..=2 {
        let shots = vec![shot.clone(); count];
        let (text, context) = composer::message(
            "",
            &Outgoing {
                attachments: shots,
                preview_annotations: vec![pictured.clone()],
                ..Default::default()
            },
        )
        .unwrap();
        let records = &context.unwrap()["records"];
        assert!(!text.contains("t3-context://v1/image/"));
        if count == 1 {
            let image = &records[1];
            assert_eq!(image["attachmentId"], shot.id);
            assert_eq!(image["label"], shot.name);
            assert_eq!(image["mimeType"], shot.mime_type);
            assert_eq!(image["sizeBytes"], shot.size_bytes);
            assert_eq!(records[0]["screenshotContextId"], image["contextId"]);
        } else {
            assert_eq!(records.as_array().unwrap().len(), 1);
            assert!(records[0].get("screenshotContextId").is_none());
        }
    }
}

#[test]
fn a_thread_added_to_a_message_goes_along_as_a_record_the_agent_can_read() {
    let side = ThreadReference {
        environment: "env-1".into(),
        thread: "thread-2".into(),
        title: "Why [this]?\n".into(),
    };
    let (text, context) = composer::message(
        "Use it.",
        &Outgoing {
            threads: vec![side],
            ..Default::default()
        },
    )
    .unwrap();
    let record = &context.unwrap()["records"][0];
    assert_eq!(record["kind"], "thread");
    assert_eq!(record["environmentId"], "env-1");
    assert_eq!(record["threadId"], "thread-2");
    assert_eq!(record["title"], "Why this ?");
    let id = record["contextId"].as_str().unwrap();
    assert_eq!(
        text,
        format!("[Why this ?](t3-context://v1/thread/{id}) Use it.")
    );
}

#[test]
fn annotations_count_only_kept_elements_and_bound_the_message() {
    let mut long = annotation(
        &"x".repeat(9000),
        (0..51).map(|id| element(id, "<div/>")).collect(),
    );
    long.elements[0].id = "e".repeat(3000);
    long.region_count = 1;
    let marked = PreviewAnnotation {
        region_count: 2,
        stroke_count: 1,
        ..annotation("", vec![])
    };
    let (_, context) = composer::message(
        "",
        &Outgoing {
            preview_annotations: vec![long, marked],
            ..Default::default()
        },
    )
    .unwrap();
    let records = &context.unwrap()["records"];
    let record = &records[0];
    let comment = record["comment"].as_str().unwrap();
    assert_eq!(comment.encode_utf16().count(), 8000);
    assert!(comment.ends_with("\n… truncated …"));
    assert_eq!(record["label"], format!("{}…", "x".repeat(47)));
    assert_eq!(record["elementIds"].as_array().unwrap().len(), 50);
    assert_eq!(record["elementIds"][0], format!("{}…", "e".repeat(2047)));
    assert_eq!(
        record["targetSummary"],
        "50 selected elements, 1 marked region"
    );
    assert!(record.get("strokeCount").is_none());
    assert_eq!(record["styleChangeDetails"], serde_json::json!([]));
    assert_eq!(records[1]["targetSummary"], "2 marked regions, 1 drawing");
    let many = vec![annotation("", vec![]); 201];
    assert!(
        composer::message(
            "",
            &Outgoing {
                preview_annotations: many,
                ..Default::default()
            }
        )
        .is_err()
    );
    let heavy = vec![annotation("", vec![element(0, &"x".repeat(4000)); 50]); 45];
    assert!(
        composer::message(
            "",
            &Outgoing {
                preview_annotations: heavy,
                ..Default::default()
            }
        )
        .is_err()
    );
}

#[test]
fn a_review_comment_keeps_within_the_limits_t3_enforces() {
    let long = ReviewComment {
        section_id: "s".repeat(300),
        section_title: "t".repeat(3_000),
        file_path: "🦀".repeat(1_100),
        start_index: 2,
        end_index: 3,
        range_label: "r".repeat(3_000),
        text: "x".repeat(20_000),
        diff: "y".repeat(40_000),
        fence_language: Some("l".repeat(100)),
    };
    let (_, context) = crate::review::entry(&long).unwrap();
    let record = &context;
    for (field, max) in [
        ("sectionId", 255),
        ("sectionTitle", 2_048),
        ("filePath", 2_048),
        ("rangeLabel", 2_048),
        ("fenceLanguage", 64),
        ("label", 200),
        ("text", 16_000),
        ("diff", 32_000),
    ] {
        let value = record[field].as_str().unwrap();
        assert!(
            value.encode_utf16().count() <= max,
            "{field} keeps T3's limit of {max} UTF-16 units"
        );
    }
    assert_eq!(
        record["text"].as_str().unwrap().encode_utf16().count(),
        16_000
    );
    for invalid in [
        ReviewComment {
            start_index: 3,
            end_index: 2,
            ..long.clone()
        },
        ReviewComment {
            section_id: String::new(),
            ..long
        },
    ] {
        assert!(crate::review::entry(&invalid).is_err());
    }
}
