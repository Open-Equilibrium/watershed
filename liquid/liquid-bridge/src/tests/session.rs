use meta_harness_core::{PreviewAnnotation, ReviewComment};

use crate::api::session::{
    BridgePreviewAnnotation, BridgePreviewElement, BridgePreviewRect, BridgeReviewComment,
    BridgeStyleChange, run,
};

#[test]
fn a_review_comment_keeps_its_location_and_clamps_negative_lines_to_zero() {
    let comment = ReviewComment::from(BridgeReviewComment {
        section_id: "s1".to_owned(),
        section_title: "Diff".to_owned(),
        file_path: "src/lib.rs".to_owned(),
        start_index: -4,
        end_index: 12,
        range_label: "lines 1-12".to_owned(),
        text: "Check this.".to_owned(),
        diff: "+ one".to_owned(),
        fence_language: Some("rust".to_owned()),
    });
    assert_eq!((comment.start_index, comment.end_index), (0, 12));
    assert_eq!(comment.file_path, "src/lib.rs");
    assert_eq!(comment.fence_language.as_deref(), Some("rust"));
}

#[test]
fn a_preview_annotation_keeps_its_page_comment_targets_and_counts_through_the_bridge() {
    let annotation = PreviewAnnotation::from(BridgePreviewAnnotation {
        page_url: "http://localhost:3000/".to_owned(),
        page_title: Some("Home".to_owned()),
        comment: "Make this larger.".to_owned(),
        elements: vec![BridgePreviewElement {
            id: "element-1".to_owned(),
            selector: Some("h1".to_owned()),
            tag_name: "h1".to_owned(),
            html_preview: "<h1>Hi</h1>".to_owned(),
            styles: "color: red".to_owned(),
            rect: BridgePreviewRect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 40.0,
            },
        }],
        region_count: 2,
        stroke_count: 3,
        screenshot: Some("preview-annotation-1.png".to_owned()),
        style_changes: vec![BridgeStyleChange {
            target_id: "element-1".to_owned(),
            selector: Some("h1".to_owned()),
            property: "color".to_owned(),
            previous_value: "red".to_owned(),
            value: "blue".to_owned(),
        }],
    });
    assert_eq!(annotation.page_title.as_deref(), Some("Home"));
    assert_eq!(annotation.comment, "Make this larger.");
    assert_eq!(annotation.elements[0].id, "element-1");
    assert_eq!(annotation.elements[0].rect.width, 100.0);
    assert_eq!((annotation.region_count, annotation.stroke_count), (2, 3));
    assert_eq!(annotation.style_changes[0].previous_value, "red");
    assert_eq!(annotation.style_changes[0].selector.as_deref(), Some("h1"));
    assert_eq!(
        annotation.screenshot.as_deref(),
        Some("preview-annotation-1.png")
    );
}

#[test]
fn a_synchronous_call_returns_its_result_inside_either_tokio_runtime_flavor() {
    let current = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime starts");
    assert_eq!(current.block_on(async { run(async { 7 }) }), 7);

    let multi = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("runtime starts");
    assert_eq!(multi.block_on(async { run(async { 8 }) }), 8);
}
