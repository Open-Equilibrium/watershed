use crate::{PreviewAnnotation, PreviewElement, PreviewRect, composer};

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
    }
}

#[test]
fn a_message_keeps_within_the_record_limits_t3_enforces() {
    let long = annotation(
        &"x".repeat(9_000),
        (0..51).map(|id| element(id, "<div></div>")).collect(),
    );
    let (_, context) = composer::message("", &[], std::slice::from_ref(&long)).unwrap();
    let record = &context.unwrap()["records"][0];
    assert_eq!(
        record["comment"].as_str().unwrap().encode_utf16().count(),
        8_000,
        "a comment keeps 8,000 UTF-16 units, marked as truncated"
    );
    assert_eq!(record["label"], format!("{}…", "x".repeat(47)));
    assert_eq!(record["elementIds"].as_array().unwrap().len(), 50);

    let many = vec![annotation("", Vec::new()); 201];
    assert!(composer::message("", &[], &many).is_err());

    let html = "x".repeat(8_000);
    let heavy = (0..45)
        .map(|_| annotation("", (0..50).map(|id| element(id, &html)).collect()))
        .collect::<Vec<_>>();
    assert!(
        composer::message("", &[], &heavy).is_err(),
        "a message refuses more than 16,000,000 serialized characters of records"
    );
}
