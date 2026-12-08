use super::super::super::{helpers::empty_workspace, test_support::TempWorkspace};
use super::super::recovery_fixtures::standard_review_recovery_writer;
use super::review_run_dir;
use crate::runtime::{
    conversations::ConversationEventWriter,
    types::{
        CONTEXT_MANIFEST_STREAM_LIMITS, EVENT_STREAM_LIMITS, MAX_CANONICAL_EVENT_BYTES,
        MAX_SESSION_SEGMENT_BYTES,
    },
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn productive_recovery_header_fixture(name: &str) -> (TempWorkspace, PathBuf, String) {
    let workspace = empty_workspace(name);
    standard_review_recovery_writer(&workspace, None, &Default::default());
    let path = review_run_dir(&workspace, "review-1").join("recovery.jsonl");
    let header = fs::read_to_string(&path).expect("recovery header reads");
    (workspace, path, header)
}

fn assert_conversation_recovery_prefix_open_fails(workspace: &Path, reason: &str) {
    assert!(
        ConversationEventWriter::open_for_recovery(workspace, "review", "review-1", false, None)
            .is_err(),
        "{reason}"
    );
}

fn assert_conversation_recovery_prefix_rejects(workspace: &Path, limit_message: &str) {
    let Err(error) =
        ConversationEventWriter::open_for_recovery(workspace, "review", "review-1", false, None)
    else {
        panic!("recovery prefix violating `{limit_message}` was accepted");
    };
    assert!(error.to_string().contains(limit_message), "{error}");
}

fn canonical_record(len: usize) -> Vec<u8> {
    let mut record = b"{\"p\":\"".to_vec();
    record.resize(len - 3, b'x');
    record.extend_from_slice(b"\"}\n");
    record
}

fn canonical_records(len: usize) -> Vec<u8> {
    const RECORD_BYTES: usize = 1024;
    let mut bytes = Vec::with_capacity(len);
    let mut remaining = len;
    while remaining > RECORD_BYTES + 9 {
        bytes.extend(canonical_record(RECORD_BYTES));
        remaining -= RECORD_BYTES;
    }
    bytes.extend(canonical_record(remaining));
    bytes
}

#[test]
fn productive_recovery_prefix_rejects_bounded_stream_corruption() {
    let (workspace, _, _) = productive_recovery_header_fixture("recovery-prefix-segment-count");
    let run = review_run_dir(&workspace, "review-1");
    for ordinal in 2..=EVENT_STREAM_LIMITS.max_segments + 1 {
        fs::write(run.join(format!("events.{ordinal:06}.jsonl")), b"")
            .expect("excess event segment writes");
    }
    assert_conversation_recovery_prefix_open_fails(&workspace, "event segment count is bounded");

    let (workspace, _, _) = productive_recovery_header_fixture("recovery-prefix-segment-size");
    fs::write(
        review_run_dir(&workspace, "review-1").join("events.jsonl"),
        canonical_records(usize::try_from(MAX_SESSION_SEGMENT_BYTES + 1).expect("segment fits")),
    )
    .expect("oversized event segment writes");
    assert_conversation_recovery_prefix_rejects(
        &workspace,
        "prefix segment exceeds its byte limit",
    );

    let (workspace, _, _) = productive_recovery_header_fixture("recovery-prefix-empty-segment");
    fs::write(
        review_run_dir(&workspace, "review-1").join("events.000002.jsonl"),
        b"",
    )
    .expect("empty final event segment writes");
    assert_conversation_recovery_prefix_open_fails(
        &workspace,
        "an empty non-final event segment is rejected",
    );

    let (workspace, _, _) = productive_recovery_header_fixture("recovery-prefix-unterminated");
    let run = review_run_dir(&workspace, "review-1");
    fs::write(run.join("events.jsonl"), b"{}").expect("event prefix writes");
    fs::write(run.join("events.000002.jsonl"), b"{}\n")
        .expect("complete final event segment writes");
    assert_conversation_recovery_prefix_rejects(&workspace, "prefix must end with LF");

    let (workspace, _, _) = productive_recovery_header_fixture("recovery-prefix-record-size");
    fs::write(
        review_run_dir(&workspace, "review-1").join("events.jsonl"),
        canonical_record(MAX_CANONICAL_EVENT_BYTES + 1),
    )
    .expect("oversized event record writes");
    assert_conversation_recovery_prefix_rejects(&workspace, "prefix record exceeds its byte limit");

    let (workspace, _, _) = productive_recovery_header_fixture("recovery-prefix-crlf");
    fs::write(
        review_run_dir(&workspace, "review-1").join("events.jsonl"),
        b"{}\r\n",
    )
    .expect("CRLF event prefix writes");
    assert_conversation_recovery_prefix_open_fails(&workspace, "event prefix requires LF framing");

    let (workspace, _, _) = productive_recovery_header_fixture("recovery-prefix-total-size");
    let run = review_run_dir(&workspace, "review-1");
    let full_segment = usize::try_from(MAX_SESSION_SEGMENT_BYTES * 3 / 4).expect("segment fits");
    for ordinal in 1..=CONTEXT_MANIFEST_STREAM_LIMITS.max_segments {
        let path = if ordinal == 1 {
            run.join("contexts.jsonl")
        } else {
            run.join(format!("contexts.{ordinal:06}.jsonl"))
        };
        let bytes = if ordinal == CONTEXT_MANIFEST_STREAM_LIMITS.max_segments {
            canonical_record(9)
        } else {
            canonical_records(full_segment)
        };
        fs::write(path, bytes).expect("context segment writes");
    }
    assert_conversation_recovery_prefix_rejects(&workspace, "prefix exceeds its byte limit");
}
