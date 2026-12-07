use meta_harness_core::ReviewComment;

use crate::api::session::{BridgeReviewComment, run};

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
