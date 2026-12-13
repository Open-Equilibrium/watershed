use crate::{
    Attachment, AttachmentKind, PreviewAnnotation, PreviewElement, PreviewRect, PreviewStyleChange,
    ReviewComment, composer,
};

fn element(id: usize, html: &str) -> PreviewElement {
    PreviewElement {
        id: format!("element-{id}"),
        selector: Some("main > div".to_owned()),
        tag_name: "DIV".to_owned(),
        html_preview: html.to_owned(),
        styles: html.to_owned(),
        rect: PreviewRect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
    }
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
fn style_changes_reach_the_record_as_t3_words_and_details_them() {
    let restyled = PreviewAnnotation {
        style_changes: vec![
            PreviewStyleChange {
                target_id: "element-1".to_owned(),
                selector: Some("main > h1".to_owned()),
                property: "font-size".to_owned(),
                previous_value: "16px".to_owned(),
                value: "24px".to_owned(),
            },
            PreviewStyleChange {
                target_id: "element-1".to_owned(),
                selector: None,
                property: "gap".to_owned(),
                previous_value: String::new(),
                value: "8px".to_owned(),
            },
        ],
        ..annotation("", vec![element(0, "<h1></h1>")])
    };
    let (_, context) = composer::message("", &[], &[restyled], &[]).unwrap();
    let record = &context.unwrap()["records"][0];
    assert_eq!(
        record["styleChanges"],
        serde_json::json!(["font-size: 16px → 24px", "gap: (unset) → 8px"])
    );
    assert_eq!(
        record["styleChangeDetails"][0],
        serde_json::json!({
            "targetId": "element-1",
            "selector": "main > h1",
            "property": "font-size",
            "previousValue": "16px",
            "value": "24px",
        })
    );
    assert_eq!(
        record["styleChangeDetails"][1]["selector"],
        serde_json::Value::Null
    );
}

#[test]
fn a_screenshot_rides_as_t3s_image_record_only_while_its_attachment_is_sent() {
    let shot = Attachment {
        kind: AttachmentKind::Image,
        id: "upload-1".to_owned(),
        name: "preview-annotation-1.png".to_owned(),
        mime_type: "image/png".to_owned(),
        size_bytes: 42,
    };
    let pictured = PreviewAnnotation {
        screenshot: Some(shot.name.clone()),
        ..annotation("Move this.", vec![element(0, "<div></div>")])
    };
    let (text, context) = composer::message(
        "Fix it",
        &[],
        std::slice::from_ref(&pictured),
        std::slice::from_ref(&shot),
    )
    .unwrap();
    let records = context.unwrap()["records"].as_array().unwrap().clone();
    let image = records.iter().find(|r| r["kind"] == "image").unwrap();
    assert_eq!(image["attachmentId"], "upload-1");
    assert_eq!(image["name"], "preview-annotation-1.png");
    assert_eq!(image["label"], "preview-annotation-1.png");
    assert_eq!(image["mimeType"], "image/png");
    assert_eq!(image["sizeBytes"], 42);
    let annotated = records
        .iter()
        .find(|r| r["kind"] == "preview-annotation")
        .unwrap();
    assert_eq!(annotated["screenshotContextId"], image["contextId"]);
    assert!(
        !text.contains("t3-context://v1/image/"),
        "T3 links the screenshot through the annotation, not the message text"
    );

    let (_, context) = composer::message("", &[], std::slice::from_ref(&pictured), &[]).unwrap();
    let records = &context.unwrap()["records"];
    assert_eq!(records.as_array().unwrap().len(), 1);
    assert!(
        records[0].get("screenshotContextId").is_none(),
        "a screenshot removed from the composer is not referenced"
    );

    let twin = Attachment {
        id: "upload-2".to_owned(),
        ..shot.clone()
    };
    let (_, context) = composer::message("", &[], &[pictured], &[shot, twin]).unwrap();
    assert!(
        context.unwrap()["records"][0]
            .get("screenshotContextId")
            .is_none(),
        "a screenshot name two attachments share binds neither"
    );
}

#[test]
fn regions_and_drawings_reach_the_record_as_t3_counts_them() {
    let marked = PreviewAnnotation {
        region_count: 2,
        stroke_count: 1,
        ..annotation("", Vec::new())
    };
    let mixed = PreviewAnnotation {
        region_count: 1,
        ..annotation("", vec![element(0, "<div></div>")])
    };
    let (_, context) = composer::message("", &[], &[marked, mixed], &[]).unwrap();
    let records = &context.unwrap()["records"];
    assert_eq!(records[0]["targetSummary"], "2 marked regions, 1 drawing");
    assert_eq!(records[0]["regionCount"], 2);
    assert_eq!(records[0]["strokeCount"], 1);
    assert_eq!(
        records[1]["targetSummary"],
        "1 selected element, 1 marked region"
    );
    assert!(
        records[1].get("strokeCount").is_none(),
        "T3 leaves out a count of zero"
    );
    assert_eq!(records[1]["styleChangeDetails"], serde_json::json!([]));
}

#[test]
fn a_message_keeps_within_the_record_limits_t3_enforces() {
    let long = annotation(
        &"x".repeat(9_000),
        (0..51).map(|id| element(id, "<div></div>")).collect(),
    );
    let (_, context) = composer::message("", &[], std::slice::from_ref(&long), &[]).unwrap();
    let record = &context.unwrap()["records"][0];
    assert_eq!(
        record["comment"].as_str().unwrap().encode_utf16().count(),
        8_000,
        "a comment keeps 8,000 UTF-16 units, marked as truncated"
    );
    assert!(
        record["comment"]
            .as_str()
            .unwrap()
            .ends_with("\n… truncated …"),
        "a comment carries T3's truncation marker"
    );
    assert_eq!(record["label"], format!("{}…", "x".repeat(47)));
    assert_eq!(record["elementIds"].as_array().unwrap().len(), 50);
    assert_eq!(
        record["targetSummary"], "50 selected elements",
        "the summary counts the elements the record keeps"
    );

    let many = vec![annotation("", Vec::new()); 201];
    assert!(composer::message("", &[], &many, &[]).is_err());

    let html = "x".repeat(8_000);
    let heavy = (0..45)
        .map(|_| annotation("", (0..50).map(|id| element(id, &html)).collect()))
        .collect::<Vec<_>>();
    assert!(
        composer::message("", &[], &heavy, &[]).is_err(),
        "a message refuses more than 16,000,000 serialized characters of records"
    );
}

#[test]
fn an_element_id_keeps_within_t3s_short_string_limit() {
    let mut target = element(0, "<div></div>");
    target.id = "e".repeat(3_000);
    let (_, context) = composer::message(
        "",
        &[],
        std::slice::from_ref(&annotation("", vec![target])),
        &[],
    )
    .unwrap();
    let id = context.unwrap()["records"][0]["elementIds"][0]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        id.encode_utf16().count(),
        2_048,
        "an element ID keeps T3's short string limit of 2,048 UTF-16 units, marked as truncated"
    );
    assert!(id.ends_with('…'));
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
    let (_, context) = composer::message("", std::slice::from_ref(&long), &[], &[]).unwrap();
    let record = &context.unwrap()["records"][0];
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
        16_000,
        "a review text keeps its limit, marked as truncated"
    );
    assert!(
        composer::message(
            "",
            &[ReviewComment {
                start_index: 3,
                end_index: 2,
                ..long.clone()
            }],
            &[],
            &[]
        )
        .is_err(),
        "a review comment whose range ends before it starts is refused, not dropped by T3"
    );
    assert!(
        composer::message(
            "",
            &[ReviewComment {
                section_id: String::new(),
                ..long
            }],
            &[],
            &[]
        )
        .is_err(),
        "a review comment without a section is refused, not dropped by T3"
    );
}
