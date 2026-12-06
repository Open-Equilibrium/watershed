use super::super::super::{
    helpers::{empty_workspace, event_line},
    support::event_timestamp,
    test_support::expected_stream,
};
use super::super::{
    FLOW_HASH, REGISTRY_HASH, create_review_run, entry,
    history_support::{assert_history_validation_scratch_is_empty, write_history_records},
};
use crate::runtime::{
    conversations::{
        create_conversation_run, history_index_limits_for_test, read_conversation_history,
        take_history_index_metrics_for_test, with_event_identifier_digest_collision_for_test,
    },
    types::MAX_SESSION_SEGMENT_BYTES,
};
use proto::{EventEnvelope, EventType};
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

fn segment_leaf(ordinal: u64) -> String {
    if ordinal == 1 {
        "events.jsonl".to_owned()
    } else {
        format!("events.{ordinal:06}.jsonl")
    }
}

#[test]
fn conversation_history_resolves_event_identifier_digest_collisions_exactly() {
    let workspace = empty_workspace("conversation-history-identifier-collision");
    let terminal_sequence = write_hello_flow_history(&workspace);

    let history = read_conversation_history(&workspace, "review")
        .expect("nested Flow and Tool identifiers replay exactly");
    assert_eq!(history[0].event_sequence, terminal_sequence);
    with_event_identifier_digest_collision_for_test(|| {
        read_conversation_history(&workspace, "review")
    })
    .expect("distinct identifiers remain distinct through a digest collision");
    assert_history_validation_scratch_is_empty(&workspace);
}

#[test]
fn conversation_history_rejects_duplicate_event_identity_with_and_without_digest_collision() {
    let workspace = empty_workspace("conversation-history-collision-duplicate");
    let mut events = create_hello_flow_run(&workspace)
        .lines()
        .map(|line| serde_json::from_str::<EventEnvelope>(line).expect("golden event parses"))
        .collect::<Vec<_>>();
    let duplicate = events
        .first()
        .expect("golden stream is non-empty")
        .event_id
        .clone();
    let terminal = events
        .last_mut()
        .expect("golden stream has a terminal event");
    terminal.event_id = duplicate;
    let terminal_sequence = terminal.sequence;
    let events = events
        .iter()
        .map(|event| event.canonical_jsonl().expect("event serializes"))
        .collect::<String>();
    write_run_events(&workspace, "hello-flow", events);
    write_history_records(
        &workspace,
        "review",
        [entry("root", None, "hello-flow", terminal_sequence)],
    );

    for collide in [false, true] {
        let read = || read_conversation_history(&workspace, "review");
        let result = if collide {
            with_event_identifier_digest_collision_for_test(read)
        } else {
            read()
        };
        let error = result.expect_err("exact duplicate event identifiers must fail closed");
        assert!(error.to_string().contains("unique event_id"), "{error}");
        assert_history_validation_scratch_is_empty(&workspace);
    }
}

#[test]
fn conversation_history_event_pointer_state_stays_within_the_memory_budget() {
    const FLOW_COUNT: usize = 512;
    const FLOW_ID_BYTES: usize = 47_000;
    let workspace = empty_workspace("conversation-history-event-memory");
    create_review_run(&workspace);
    let run = crate::tests::helpers::workspace_session_dir(&workspace).join("review/runs/review-1");
    let mut segment = String::new();
    let mut segment_ordinal = 1u64;
    let mut sequence = 1u64;
    let started = EventEnvelope::new(
        "event-session-started",
        EventType::SessionStarted,
        "review-1",
        sequence,
        event_timestamp(sequence),
        "flow-agent-cli",
        serde_json::json!({}),
    )
    .canonical_jsonl()
    .expect("session event serializes");
    segment.push_str(&started);
    for index in 0..FLOW_COUNT {
        let prefix = format!("flow-{index:03}-");
        let flow_id = format!("{prefix}{}", "x".repeat(FLOW_ID_BYTES - prefix.len()));
        for event_type in [EventType::FlowStarted, EventType::FlowCompleted] {
            sequence += 1;
            let line = event_line(
                &format!("event-{sequence}"),
                event_type,
                "review-1",
                sequence,
                Some(&flow_id),
                serde_json::json!({"flow_definition_id":"review-flow"}),
            );
            if segment.len() + line.len() > MAX_SESSION_SEGMENT_BYTES as usize {
                fs::write(run.join(segment_leaf(segment_ordinal)), &segment)
                    .expect("event segment writes");
                segment.clear();
                segment_ordinal += 1;
            }
            segment.push_str(&line);
        }
    }
    fs::write(run.join(segment_leaf(segment_ordinal)), segment)
        .expect("final event segment writes");
    write_history_records(
        &workspace,
        "review",
        [entry("root", None, "review-1", sequence)],
    );

    read_conversation_history(&workspace, "review").expect("valid history reads");
    let metrics = take_history_index_metrics_for_test().expect("index metrics are recorded");
    let (memory_limit, _, work_reserve, _) =
        history_index_limits_for_test(metrics.entries).expect("scratch limit is representable");
    assert!(metrics.scratch_peak <= metrics.scratch_limit);
    assert!(metrics.event_scratch_bound <= work_reserve);
    assert!(metrics.memory_bound <= memory_limit);
    assert!(metrics.event_memory_bound <= memory_limit);
    assert!(
        metrics.event_state_payload_peak <= memory_limit,
        "event state payload lower bound {} exceeds memory limit {memory_limit}",
        metrics.event_state_payload_peak
    );
    assert!(metrics.event_work <= metrics.event_work_limit);
    assert!(metrics.work <= metrics.work_limit);
}
