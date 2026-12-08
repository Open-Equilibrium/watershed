use super::super::helpers::{empty_workspace, workspace_session_dir};
use super::{create_review_run, recovery_fixtures::message_prefix_events};
use crate::runtime::{
    conversations::{
        ConversationEventWriter,
        set_conversation_out_of_band_append_before_next_append_for_path_for_test,
    },
    event_writer::RuntimeEventSink,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn review_run(workspace: &Path) -> PathBuf {
    workspace_session_dir(workspace).join("review/runs/review-1")
}

fn open_review_writer(workspace: &Path) -> ConversationEventWriter {
    ConversationEventWriter::open(workspace, "review", "review-1", false)
        .expect("conversation writer opens")
}

#[test]
fn conversation_writer_rejects_an_out_of_band_append_between_commits() {
    let workspace = empty_workspace("conversation-writer-out-of-band-append");
    create_review_run(&workspace);
    let events_path = review_run(&workspace).join("events.jsonl");
    let mut writer = open_review_writer(&workspace);
    let [first, second, _] = message_prefix_events();
    let first_canonical = first.canonical_jsonl().expect("first event canonicalizes");
    writer
        .commit(&first, &first_canonical, None)
        .expect("first event commits");

    let second_canonical = second
        .canonical_jsonl()
        .expect("second event canonicalizes");
    set_conversation_out_of_band_append_before_next_append_for_path_for_test(
        &events_path,
        second_canonical.as_bytes().to_vec(),
    );

    writer
        .commit(&second, &second_canonical, None)
        .expect_err("an out-of-band append fails closed");
    assert_eq!(
        fs::read_to_string(&events_path).expect("event stream reads after rejection"),
        format!("{first_canonical}{second_canonical}"),
        "the rejected commit must not add a duplicate event"
    );
}
