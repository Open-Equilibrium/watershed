use super::support::{
    FakeToolExecutor, MemoryAttempts, RejectingReservationSink, ScriptedProvider,
    smoke_productive_execution_fixture, string_provider_turn,
};
use crate::runtime::{
    conversations::MAX_CONVERSATION_RECORD_BYTES,
    productive::{
        MAX_ACCUMULATED_PROVIDER_INPUT_BYTES, MAX_DURABLE_PROVIDER_OUTPUT_BYTES,
        MAX_PROVIDER_MESSAGE_DELTA_CHUNKS, PRODUCTIVE_CLOSURE_OBJECT_BYTES,
        PRODUCTIVE_CLOSURE_OBJECTS, PRODUCTIVE_CLOSURE_RECORDS,
        PRODUCTIVE_METADATA_RESERVATION_BYTES, PROVIDER_EVENT_RESERVATION_BYTES, ProviderInput,
        execute_productive_flow_with_tool_executor,
    },
    productive_capacity::{
        ProductiveDispatchReservation, ProductiveStorageUsage,
        validate_productive_dispatch_capacity,
    },
    types::{
        CONTEXT_MANIFEST_STREAM_LIMITS, EVENT_STREAM_LIMITS, MAX_FLOW_EVENTS,
        MAX_SESSION_CONTEXT_MANIFEST_BYTES, MAX_SESSION_EVENT_BYTES, MAX_SESSION_METADATA_BYTES,
        MAX_SESSION_OBJECT_BYTES, MAX_SESSION_OBJECT_TOTAL_BYTES, MAX_SESSION_OBJECTS,
        MAX_SESSION_SEGMENT_BYTES,
    },
};
use proto::EventType;

#[test]
fn provider_input_aggregate_budget() {
    let mut exact = ProviderInput::new();
    exact
        .push(serde_json::Value::String(
            "x".repeat(MAX_ACCUMULATED_PROVIDER_INPUT_BYTES - 4),
        ))
        .expect("exact canonical input limit is accepted");
    assert_eq!(
        exact.canonical_bytes(),
        MAX_ACCUMULATED_PROVIDER_INPUT_BYTES
    );
    drop(exact);

    let mut excess = ProviderInput::new();
    let error = excess
        .push(serde_json::Value::String(
            "x".repeat(MAX_ACCUMULATED_PROVIDER_INPUT_BYTES - 3),
        ))
        .expect_err("one canonical byte beyond the input limit is rejected");
    assert!(
        error
            .to_string()
            .contains(&(MAX_ACCUMULATED_PROVIDER_INPUT_BYTES + 1).to_string()),
        "{error}"
    );
    assert!(excess.items().is_empty(), "rejected item is not retained");
}

#[test]
fn productive_dispatch_capacity_accepts_exact_limits_and_rejects_one_beyond() {
    let reservation = ProductiveDispatchReservation {
        context_bytes: 3,
        event_bytes: PROVIDER_EVENT_RESERVATION_BYTES,
        event_count: 5,
        event_record_bytes: 1,
        metadata_bytes: PRODUCTIVE_METADATA_RESERVATION_BYTES,
        object_bytes: MAX_DURABLE_PROVIDER_OUTPUT_BYTES as u64,
        object_count: 4,
    };
    let exact = ProductiveStorageUsage {
        context_bytes: MAX_SESSION_CONTEXT_MANIFEST_BYTES - reservation.context_bytes,
        context_segment_count: 1,
        context_tail_bytes: 0,
        event_bytes: MAX_SESSION_EVENT_BYTES - reservation.event_bytes,
        event_count: MAX_FLOW_EVENTS - reservation.event_count,
        event_segment_count: 1,
        event_tail_bytes: 0,
        metadata_bytes: MAX_SESSION_METADATA_BYTES - reservation.metadata_bytes,
        object_bytes: MAX_SESSION_OBJECT_TOTAL_BYTES - reservation.object_bytes,
        object_count: MAX_SESSION_OBJECTS - reservation.object_count,
    };
    validate_productive_dispatch_capacity(exact, reservation)
        .expect("every exact selected limit is accepted");

    for excess in [
        ProductiveStorageUsage {
            context_bytes: exact.context_bytes + 1,
            ..exact
        },
        ProductiveStorageUsage {
            event_bytes: exact.event_bytes + 1,
            ..exact
        },
        ProductiveStorageUsage {
            event_count: exact.event_count + 1,
            ..exact
        },
        ProductiveStorageUsage {
            metadata_bytes: exact.metadata_bytes + 1,
            ..exact
        },
        ProductiveStorageUsage {
            object_bytes: exact.object_bytes + 1,
            ..exact
        },
        ProductiveStorageUsage {
            object_count: exact.object_count + 1,
            ..exact
        },
    ] {
        validate_productive_dispatch_capacity(excess, reservation)
            .expect_err("one beyond a selected limit is rejected");
    }
}

#[test]
fn productive_dispatch_capacity_enforces_stream_segment_boundaries() {
    const RECORD_BYTES: u64 = 17;

    for (label, max_segments, is_context) in [
        ("event", EVENT_STREAM_LIMITS.max_segments, false),
        (
            "context manifest",
            CONTEXT_MANIFEST_STREAM_LIMITS.max_segments,
            true,
        ),
    ] {
        for (case, segment_count, tail_bytes, expected_error) in [
            (
                "exact final-segment fit",
                max_segments,
                MAX_SESSION_SEGMENT_BYTES - RECORD_BYTES,
                None,
            ),
            (
                "rollover into final segment",
                max_segments - 1,
                MAX_SESSION_SEGMENT_BYTES - RECORD_BYTES + 1,
                None,
            ),
            (
                "rollover beyond final segment",
                max_segments,
                MAX_SESSION_SEGMENT_BYTES - RECORD_BYTES + 1,
                Some("exceeds max"),
            ),
            (
                "missing current segment",
                0,
                0,
                Some("has invalid segment capacity"),
            ),
        ] {
            let mut usage = ProductiveStorageUsage::default();
            let mut reservation = ProductiveDispatchReservation::default();
            if is_context {
                usage.context_segment_count = segment_count;
                usage.context_tail_bytes = tail_bytes;
                reservation.context_bytes = RECORD_BYTES;
            } else {
                usage.event_segment_count = segment_count;
                usage.event_tail_bytes = tail_bytes;
                reservation.event_bytes = RECORD_BYTES;
                reservation.event_count = 1;
                reservation.event_record_bytes = RECORD_BYTES;
            }

            let result = validate_productive_dispatch_capacity(usage, reservation);
            match expected_error {
                Some(expected) => assert!(
                    result
                        .expect_err(case)
                        .to_string()
                        .contains(&format!("productive {label} reservation {expected}")),
                    "{label}: {case}"
                ),
                None => result.unwrap_or_else(|error| panic!("{label}: {case}: {error}")),
            }
        }
    }
}

#[test]
fn provider_dispatch_reservation() {
    let (_workspace, fixture) = smoke_productive_execution_fixture();
    let mut provider = ScriptedProvider::new([string_provider_turn("response-final", "done")]);
    let mut attempts = MemoryAttempts::default();
    let mut sink = RejectingReservationSink::new(1);
    let mut tools = FakeToolExecutor::default();
    let execution = execute_productive_flow_with_tool_executor(
        fixture.execution(fixture.smoke_flow(), "provider-reservation-rejected"),
        &mut provider,
        &mut attempts,
        &mut sink,
        &mut tools,
    )
    .expect("reservation rejection becomes a terminal failed run");

    assert!(execution.failed);
    assert!(provider.bodies.is_empty());
    assert!(attempts.intents.is_empty());
    assert!(tools.invocations.is_empty());
    assert_eq!(sink.reservations.len(), 1);
    let reservation = sink.reservations[0];
    assert!(reservation.context_bytes > 0);
    assert_eq!(
        reservation.event_count,
        (MAX_PROVIDER_MESSAGE_DELTA_CHUNKS + PRODUCTIVE_CLOSURE_RECORDS) as u64
    );
    assert_eq!(
        (reservation.event_bytes, reservation.metadata_bytes),
        (
            PROVIDER_EVENT_RESERVATION_BYTES,
            PRODUCTIVE_METADATA_RESERVATION_BYTES
        )
    );
    assert_eq!(
        reservation.event_record_bytes,
        (MAX_CONVERSATION_RECORD_BYTES + 1) as u64
    );
    assert!(
        reservation.object_bytes
            >= MAX_DURABLE_PROVIDER_OUTPUT_BYTES as u64 + PRODUCTIVE_CLOSURE_OBJECT_BYTES
    );
    assert!(
        reservation.object_count
            >= MAX_DURABLE_PROVIDER_OUTPUT_BYTES.div_ceil(MAX_SESSION_OBJECT_BYTES as usize)
                + PRODUCTIVE_CLOSURE_OBJECTS
    );
    assert_eq!(
        sink.events.last().unwrap().event_type,
        EventType::SessionFailed
    );
}
