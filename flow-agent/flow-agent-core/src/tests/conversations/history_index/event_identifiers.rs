use super::super::super::{helpers::empty_workspace, test_support::expected_stream};
use super::super::{
    FLOW_HASH, REGISTRY_HASH, entry,
    history_support::{assert_history_validation_scratch_is_empty, write_history_records},
};
use crate::runtime::conversations::{
    create_conversation_run, read_conversation_history,
    with_event_identifier_digest_collision_for_test,
};
use proto::EventEnvelope;
use std::{fs, path::Path};

fn create_hello_flow_run(workspace: &Path) -> String {
    create_conversation_run(
        workspace,
        "review",
        "hello-flow",
        "hello-flow",
        REGISTRY_HASH,
        FLOW_HASH,
    )
    .expect("conversation run is created");
    expected_stream("hello-flow", "hello-flow.jsonl")
}

fn write_run_events(workspace: &Path, run_session_id: &str, events: impl AsRef<[u8]>) {
    fs::write(
        crate::tests::helpers::workspace_session_dir(workspace)
            .join("review/runs")
            .join(run_session_id)
            .join("events.jsonl"),
        events,
    )
    .expect("event stream writes");
}

fn write_hello_flow_history(workspace: &Path) -> u64 {
    let events = create_hello_flow_run(workspace);
    let terminal = serde_json::from_str::<EventEnvelope>(
        events
            .lines()
            .last()
            .expect("golden stream has a terminal event"),
    )
    .expect("golden terminal event parses");
    write_run_events(workspace, "hello-flow", events);
    write_history_records(
        workspace,
        "review",
        [entry("root", None, "hello-flow", terminal.sequence)],
    );
    terminal.sequence
}

#[test]
fn conversation_history_resolves_event_identifier_digest_collisions_exactly() {
    let workspace = empty_workspace("conversation-history-identifier-collision");
    write_hello_flow_history(&workspace);

    with_event_identifier_digest_collision_for_test(|| {
        read_conversation_history(&workspace, "review")
    })
    .expect("distinct identifiers remain distinct through a digest collision");
    assert_history_validation_scratch_is_empty(&workspace);
}
