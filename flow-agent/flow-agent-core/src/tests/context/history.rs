use crate::runtime::{
    context::{ContextHistory, bounded_context_array_source},
    digest::sha256_hex,
    types::{MAX_FLOW_EVENTS, MAX_SESSION_OBJECT_BYTES, RuntimeError},
};
use proto::{EventEnvelope, EventType};

fn envelope(sequence: u64, event_type: EventType, payload: serde_json::Value) -> EventEnvelope {
    EventEnvelope::new(
        format!("evt-{sequence}"),
        event_type,
        "context-history-001",
        sequence,
        "2026-01-01T00:00:00Z",
        "flow-agent-cli",
        payload,
    )
}

#[test]
fn recovery_context_round_trips_active_state_and_rejects_invalid_snapshots() {
    let mut history = ContextHistory::default();
    history.record(&envelope(
        1,
        EventType::MessageDelta,
        serde_json::json!({"message_id":"message-1","content_delta":"hello"}),
    ));
    history.record(&envelope(
        2,
        EventType::MessageCompleted,
        serde_json::json!({"message_id":"message-1","role":"assistant"}),
    ));
    history.record(&envelope(
        3,
        EventType::MessageDelta,
        serde_json::json!({"message_id":"message-2","content_delta":"pending"}),
    ));
    history.record(&envelope(
        4,
        EventType::ToolStarted,
        serde_json::json!({"tool_id":"tool-1"}),
    ));

    let object = history.recovery_object().expect("history serializes");
    assert_eq!(object.digest, sha256_hex(&object.bytes));
    let restored =
        ContextHistory::from_recovery_bytes(&object.bytes, 4).expect("history deserializes");
    assert_eq!(restored.completed_interactions, 1);
    assert_eq!(
        restored.pending_deltas["message-2"][0]["content_delta"],
        "pending"
    );
    assert_eq!(
        restored.unresolved_call_result_state(),
        serde_json::json!(["tool-1"])
    );
    let (continuity, omitted) = restored.continuity().expect("continuity compiles");
    assert_eq!(
        continuity.expect("complete interaction remains").content["deltas"][0]["content_delta"],
        "hello"
    );
    assert_eq!(omitted.recent_complete_interaction, 0);
    assert_eq!(omitted.tier_2, 0);

    for event_type in [
        EventType::ToolCompleted,
        EventType::ToolFailed,
        EventType::ToolTimedOut,
    ] {
        let mut terminal = restored.clone();
        terminal.record(&envelope(
            5,
            event_type,
            serde_json::json!({"tool_id":"tool-1"}),
        ));
        assert_eq!(
            terminal.unresolved_call_result_state(),
            serde_json::json!([])
        );
    }

    let over_budget = format!(
        "{{\"completed_interactions\":{},\"latest_completed\":{{\"deltas\":[],\"payload\":{{}},\"sequence\":{}}},\"pending_deltas\":{{}},\"unresolved_tools\":[]}}",
        MAX_FLOW_EVENTS + 1,
        MAX_FLOW_EVENTS + 1,
    );
    let invalid = [
        (
            br#"{"completed_interactions":0,"latest_completed":{"deltas":[],"payload":{},"sequence":1},"pending_deltas":{},"unresolved_tools":[]}"#.as_slice(),
            1,
            "completed interaction without a count",
        ),
        (
            br#"{"completed_interactions":1,"latest_completed":null,"pending_deltas":{},"unresolved_tools":[]}"#.as_slice(),
            1,
            "completed interaction count without an interaction",
        ),
        (
            br#"{"completed_interactions":2,"latest_completed":{"deltas":[],"payload":{},"sequence":1},"pending_deltas":{},"unresolved_tools":[]}"#.as_slice(),
            1,
            "completed interaction count exceeds the cumulative event count",
        ),
        (
            br#"{"completed_interactions":1,"latest_completed":{"deltas":[],"payload":{},"sequence":0},"pending_deltas":{},"unresolved_tools":[]}"#.as_slice(),
            1,
            "invalid event sequence",
        ),
        (
            br#"{"completed_interactions":0,"latest_completed":null,"pending_deltas":{},"unresolved_tools":[],"unknown":true}"#.as_slice(),
            1,
            "unknown field",
        ),
        (
            b"{ \"completed_interactions\":0,\"latest_completed\":null,\"pending_deltas\":{},\"unresolved_tools\":[]}".as_slice(),
            0,
            "canonical JSON",
        ),
        (
            over_budget.as_bytes(),
            u64::MAX,
            "completed interaction count exceeds event budget",
        ),
    ];
    for (bytes, cumulative_event_count, expected) in invalid {
        let error = ContextHistory::from_recovery_bytes(bytes, cumulative_event_count)
            .err()
            .expect("invalid recovery snapshot is rejected");
        assert!(
            error.to_string().contains(expected),
            "expected recovery error containing {expected}: {error}"
        );
    }
}

#[test]
fn recovery_context_rejects_a_completed_sequence_beyond_the_event_count() {
    let bytes = br#"{"completed_interactions":1,"latest_completed":{"deltas":[],"payload":{},"sequence":3},"pending_deltas":{},"unresolved_tools":[]}"#;
    let error = ContextHistory::from_recovery_bytes(bytes, 2)
        .err()
        .expect("a completed sequence beyond the event count is rejected");
    assert!(
        matches!(error, RuntimeError::Protocol(_))
            && error
                .to_string()
                .contains("completed sequence exceeds the cumulative event count"),
        "{error}"
    );
}

#[test]
fn recovery_context_enforces_object_size_and_complete_interaction_boundaries() {
    let oversized =
        vec![b'x'; usize::try_from(MAX_SESSION_OBJECT_BYTES).expect("object limit fits usize") + 1];
    assert!(
        ContextHistory::from_recovery_bytes(&oversized, 0)
            .err()
            .expect("oversized recovery context must fail")
            .to_string()
            .contains("object byte limit")
    );

    let mut history = ContextHistory::default();
    history.record(&envelope(
        1,
        EventType::MessageCompleted,
        serde_json::json!({"message_id":"message-1","role":"assistant"}),
    ));
    let (recent, omitted) = history
        .continuity()
        .expect("an interaction without deltas is intentionally omitted");
    assert!(recent.is_none());
    assert_eq!(omitted.recent_complete_interaction, 1);

    let source = bounded_context_array_source(
        "optional-items",
        [Ok(None), Ok(Some(serde_json::json!({"included": true})))],
        1_024,
    )
    .expect("omitted array entries do not consume provider context");
    assert_eq!(source.content, serde_json::json!([{"included": true}]));
}
