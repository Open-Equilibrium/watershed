use super::support::{
    FakeProvider, InjectedAttemptRecovery, MemoryAttempts, MemorySink, RecoveryObjectTerminal,
    ScriptedProvider, assert_cancelled_failure, assert_controlled_cancellation_lifecycle,
    completed_tool_result_value, disabled_smoke_productive_execution_fixture, event_of,
    fake_tool_attempt_output, has_event, recovered_attempt, run_tool_recovery,
};
use crate::runtime::{
    execution_plan::RuntimeExecution,
    openai_codex::ProviderTurn,
    productive::{execute_productive_flow_with_recovery, tool_result_value},
    responses::MAX_RESPONSES_DECODED_STREAM_BYTES,
    run_attempts::{RunAttemptKind, RunAttemptOutcome},
    tool_runner::{ToolExecutionOutcome, ToolTerminalClassification},
    types::{CANCELLED_REASON, MAX_PROVIDER_ERROR_MESSAGE_CHARS, RuntimeError},
};
use proto::EventType;
use serde_json::json;

fn provider_result(
    outcome: RunAttemptOutcome,
    classification: Option<&str>,
    exit_code: Option<i32>,
    durable_output: Option<serde_json::Value>,
) -> InjectedAttemptRecovery {
    InjectedAttemptRecovery::ProviderResult(recovered_attempt(
        RunAttemptKind::Provider,
        outcome,
        classification,
        exit_code,
        durable_output,
    ))
}

fn recover_provider(
    mut recovery: InjectedAttemptRecovery,
) -> (
    Result<RuntimeExecution, RuntimeError>,
    FakeProvider,
    MemoryAttempts,
    MemorySink,
) {
    let (_workspace, fixture) = disabled_smoke_productive_execution_fixture();
    let mut provider = FakeProvider::default();
    let mut attempts = MemoryAttempts::default();
    let mut sink = MemorySink::default();
    let result = execute_productive_flow_with_recovery(
        fixture.execution(fixture.smoke_flow(), "productive-provider-recovery"),
        &mut provider,
        &mut attempts,
        &mut sink,
        &mut recovery,
    );
    (result, provider, attempts, sink)
}

#[test]
fn productive_recovery_fails_closed_on_invalid_or_contradictory_provider_evidence() {
    use RunAttemptOutcome::{Cancelled, Completed, Failed};
    let invalid_state = Some("recovered provider attempt has an invalid terminal state");
    let failure = json!({"message": "provider failure", "schema": "flow-provider-error-v0"});
    let mut cases = vec![
        (InjectedAttemptRecovery::ProviderError, None),
        (provider_result(Failed, None, None, Some(json!({}))), None),
        (provider_result(Completed, None, None, None), None),
        (
            provider_result(Completed, Some("provider_error"), None, Some(json!({}))),
            invalid_state,
        ),
        (
            provider_result(Completed, None, Some(0), Some(json!({}))),
            invalid_state,
        ),
        (
            provider_result(Failed, Some("provider_error"), Some(1), Some(failure)),
            invalid_state,
        ),
        (
            provider_result(Cancelled, None, None, Some(json!({}))),
            invalid_state,
        ),
        (
            provider_result(Cancelled, Some("cancelled"), Some(1), Some(json!({}))),
            invalid_state,
        ),
    ];
    cases.extend(
        [
            json!([]),
            json!({}),
            json!({
                "message": "provider failure",
                "schema": "flow-provider-error-v0",
                "unexpected": true,
            }),
            json!({"schema": "flow-provider-error-v0"}),
            json!({"message": null, "schema": "flow-provider-error-v0"}),
            json!({
                "message": "x".repeat(MAX_PROVIDER_ERROR_MESSAGE_CHARS + 1),
                "schema": "flow-provider-error-v0",
            }),
            json!({
                "http_status": 100_000,
                "message": "provider failure",
                "schema": "flow-provider-error-v0",
            }),
        ]
        .map(|output| {
            let recovery = provider_result(Failed, Some("provider_error"), None, Some(output));
            (recovery, None)
        }),
    );

    for (recovery, expected) in cases {
        let (result, provider, attempts, sink) = recover_provider(recovery);
        let error = result.expect_err("invalid recovered provider evidence stops exact recovery");
        if let Some(expected) = expected {
            assert!(error.to_string().contains(expected), "{error}");
        } else {
            assert!(!error.to_string().is_empty());
            for event_type in [
                EventType::PhaseFailed,
                EventType::FlowFailed,
                EventType::SessionFailed,
            ] {
                assert!(!has_event(&sink.0, event_type));
            }
        }
        assert!(provider.bodies.is_empty(), "provider must not rerun");
        assert!(attempts.intents.is_empty(), "no new attempt is recorded");
    }
}

#[test]
fn productive_recovery_reports_a_committed_provider_terminal_without_redispatch() {
    let reply_message =
        "Flow Agent rejected the provider reply: response repeated function call id call-1";

    for (classification, durable_output, expected_terminal) in [
        (
            "provider_error",
            json!({
                "http_status": 429,
                "message": "provider capacity exhausted",
                "schema": "flow-provider-error-v0",
            }),
            "provider_error (HTTP 429): provider capacity exhausted".to_owned(),
        ),
        (
            "provider_reply_invalid",
            json!({"message": reply_message, "schema": "flow-provider-reply-invalid-v0"}),
            format!("provider_reply_invalid: {reply_message}"),
        ),
    ] {
        let recovery = provider_result(
            RunAttemptOutcome::Failed,
            Some(classification),
            None,
            Some(durable_output),
        );
        let (result, provider, attempts, sink) = recover_provider(recovery);
        let execution = result.expect("recovered provider failure closes the session");

        assert!(execution.failed);
        assert_eq!(
            execution.terminal_error.map(|error| error.to_string()),
            Some(expected_terminal)
        );
        assert!(provider.bodies.is_empty(), "provider must not rerun");
        assert!(attempts.intents.is_empty(), "no new attempt");
        assert_eq!(
            event_of(&sink.0, EventType::Error).payload["code"],
            classification
        );
    }
}

#[test]
fn productive_recovery_resumes_a_cancelled_provider_attempt() {
    let cancelled = Some(CANCELLED_REASON);
    let recovery = provider_result(RunAttemptOutcome::Cancelled, cancelled, None, None);
    let (result, provider, attempts, sink) = recover_provider(recovery);
    let execution = result.expect("recovered cancellation closes the enclosing lifecycle");

    assert_cancelled_failure(&execution);
    assert!(provider.bodies.is_empty());
    assert!(attempts.intents.is_empty());
    assert_controlled_cancellation_lifecycle(&sink.0);
}

#[test]
fn productive_recovery_stops_the_run_on_a_recorded_cleanup_unknown() {
    let mut output = fake_tool_attempt_output(completed_tool_result_value());
    output["schema"] = json!("flow-tool-attempt-output-v2");
    output["process_cleanup_unknown"] = json!(true);
    let run = run_tool_recovery(
        "productive-cleanup-unknown-recovery",
        InjectedAttemptRecovery::ToolResult(recovered_attempt(
            RunAttemptKind::Tool,
            RunAttemptOutcome::Completed,
            None,
            Some(0),
            Some(output),
        )),
    );

    let execution = run
        .result
        .expect("a recorded cleanup-unknown Tool closes the Run on recovery");
    assert!(execution.failed);
    assert!(matches!(
        execution.terminal_error,
        Some(RuntimeError::ProcessCleanupUnknown)
    ));
    assert!(
        run.tools.invocations.is_empty(),
        "recovery must not redispatch"
    );
    assert_eq!(
        run.provider.bodies.len(),
        1,
        "the Run stops before another turn"
    );
}

#[test]
fn productive_recovery_replays_tool_started_by_the_recorded_cancellation_stage() {
    for (name, durable_output, expect_tool_started) in [
        ("receiptless", None, true),
        (
            "preflight",
            Some(serde_json::json!({
                "schema": "flow-attempt-cancelled-v1",
                "stage": "preflight",
            })),
            false,
        ),
        (
            "started",
            Some(serde_json::json!({
                "schema": "flow-attempt-cancelled-v1",
                "stage": "started",
            })),
            true,
        ),
    ] {
        let run = run_tool_recovery(
            &format!("productive-cancelled-tool-{name}"),
            InjectedAttemptRecovery::ToolResult(recovered_attempt(
                RunAttemptKind::Tool,
                RunAttemptOutcome::Cancelled,
                Some(CANCELLED_REASON),
                None,
                durable_output,
            )),
        );

        let execution = run
            .result
            .expect("recovered Tool cancellation closes the enclosing lifecycle");
        assert_cancelled_failure(&execution);
        assert!(run.tools.invocations.is_empty(), "{name}: no redispatch");
        assert_eq!(run.provider.bodies.len(), 1, "{name}");
        assert_eq!(
            run.attempts.intents.len(),
            1,
            "{name}: only the Provider intent is new"
        );
        assert_eq!(
            has_event(&run.sink.0, EventType::ToolStarted),
            expect_tool_started,
            "{name}: tool.started replays only for a started cancellation"
        );
        assert_controlled_cancellation_lifecycle(&run.sink.0);
    }
}

#[test]
fn productive_recovery_closes_a_cancelled_tool_with_a_full_output_envelope() {
    let durable = tool_result_value(&ToolExecutionOutcome {
        status: RunAttemptOutcome::Cancelled,
        classification: Some(ToolTerminalClassification::Cancelled),
        exit_code: None,
        stdout: b"stdout".to_vec(),
        stderr: b"stderr".to_vec(),
    })
    .expect("cancelled Tool result becomes durable");
    for (name, wrong_request_hash) in [("valid", false), ("mismatched-request", true)] {
        let mut output = fake_tool_attempt_output(
            serde_json::to_value(&durable.value).expect("Tool value serializes"),
        );
        if wrong_request_hash {
            output["request_hash"] = serde_json::json!("sha256:wrong");
        }
        let run = run_tool_recovery(
            "productive-cancelled-tool-envelope",
            InjectedAttemptRecovery::ToolResult(recovered_attempt(
                RunAttemptKind::Tool,
                RunAttemptOutcome::Cancelled,
                Some(CANCELLED_REASON),
                None,
                Some(output),
            )),
        );

        assert!(run.tools.invocations.is_empty(), "{name}: no redispatch");
        if wrong_request_hash {
            let error = run.result.expect_err(name);
            assert!(
                matches!(error, RuntimeError::Protocol(_))
                    && error.to_string().contains("request hash"),
                "{name}: {error}"
            );
            continue;
        }
        let execution = run
            .result
            .expect("a cancelled Tool with a full output envelope recovers");
        assert!(
            matches!(execution.terminal_error, Some(RuntimeError::Cancelled)),
            "{name}"
        );
        let tool_events: Vec<EventType> = run
            .sink
            .0
            .iter()
            .map(|event| event.event_type)
            .filter(|event_type| {
                matches!(event_type, EventType::ToolStarted | EventType::ToolFailed)
            })
            .collect();
        assert_eq!(
            tool_events,
            [EventType::ToolStarted, EventType::ToolFailed],
            "{name}"
        );
    }
}

#[test]
fn productive_recovery_stops_on_tool_recovery_error_before_redispatch() {
    let run = run_tool_recovery(
        "productive-tool-recovery-error",
        InjectedAttemptRecovery::ToolError,
    );

    let error = run
        .result
        .expect_err("Tool recovery failure stops exact recovery");
    assert!(error.to_string().contains("fixture Tool recovery failure"));
    assert!(run.tools.invocations.is_empty());
    assert!(!has_event(&run.sink.0, EventType::ToolCompleted));
}

#[test]
fn productive_recovery_rejects_tampered_tool_bindings_before_redispatch() {
    type OutputMutation = fn(&mut serde_json::Value);
    let cases: [(&str, OutputMutation, &str); 4] = [
        (
            "missing-receipt",
            |output| {
                output
                    .as_object_mut()
                    .expect("attempt output is a map")
                    .remove("enforcement");
            },
            "has no enforcement receipt",
        ),
        (
            "wrong-request-hash",
            |output| output["request_hash"] = "1".repeat(64).into(),
            "does not match the prepared request hash",
        ),
        (
            "wrong-policy-digest",
            |output| output["enforcement"]["applied_policy_digest"] = "1".repeat(64).into(),
            "enforcement receipt does not match",
        ),
        (
            "inactive-flow-owned-write-protection",
            |output| output["enforcement"]["flow_owned_write_protection_active"] = false.into(),
            "enforcement receipt does not match",
        ),
    ];

    for (name, mutate, expected) in cases {
        let mut output = fake_tool_attempt_output(completed_tool_result_value());
        mutate(&mut output);
        let run = run_tool_recovery(
            &format!("productive-tool-tamper-{name}"),
            InjectedAttemptRecovery::ToolResult(recovered_attempt(
                RunAttemptKind::Tool,
                RunAttemptOutcome::Completed,
                None,
                Some(0),
                Some(output),
            )),
        );

        let error = run
            .result
            .expect_err("tampered durable Tool evidence must fail closed");
        assert!(error.to_string().contains(expected), "{name}: {error}");
        assert_eq!(run.provider.bodies.len(), 1, "{name}");
        assert!(run.tools.invocations.is_empty(), "{name}");
        assert!(!has_event(&run.sink.0, EventType::ToolCompleted), "{name}");
    }
}

#[test]
fn productive_recovery_verifies_referenced_tool_result_objects_before_continuing() {
    let mut output = fake_tool_attempt_output(completed_tool_result_value());
    output["tool_result"]["value"]["stdout"] = serde_json::json!({
        "type": "session-object",
        "value": "session-object:sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
    });
    let run = run_tool_recovery(
        "productive-missing-tool-object-fixture",
        InjectedAttemptRecovery::ToolResult(recovered_attempt(
            RunAttemptKind::Tool,
            RunAttemptOutcome::Completed,
            None,
            Some(0),
            Some(output),
        )),
    );

    let error = run
        .result
        .expect_err("missing Tool objects stop exact recovery");
    assert!(error.to_string().contains("object access is unavailable"));
    assert_eq!(run.provider.bodies.len(), 1);
    assert!(run.tools.invocations.is_empty());
    assert!(!has_event(&run.sink.0, EventType::ToolCompleted));
}

#[test]
fn maximum_provider_output_reaches_the_terminal_recovery_boundary() {
    let (_workspace, fixture) = disabled_smoke_productive_execution_fixture();
    let flow = fixture.smoke_flow();
    let prefix = "{\"type\":\"string\",\"value\":\"";
    let suffix = "\"}";
    let output_text = format!(
        "{prefix}{}{suffix}",
        "x".repeat(
            MAX_RESPONSES_DECODED_STREAM_BYTES
                .saturating_sub(prefix.len())
                .saturating_sub(suffix.len())
        )
    );
    assert_eq!(output_text.len(), MAX_RESPONSES_DECODED_STREAM_BYTES);
    let mut provider = ScriptedProvider::new([ProviderTurn {
        token_usage: None,
        response_id: "response-maximum".to_owned(),
        output_text,
        retained_items: Vec::new(),
        tool_calls: Vec::new(),
    }]);
    let mut attempts = MemoryAttempts::default();
    let mut sink = MemorySink::default();
    let mut recovery = RecoveryObjectTerminal;

    let execution = execute_productive_flow_with_recovery(
        fixture.execution(flow, "maximum-provider-output-recovery"),
        &mut provider,
        &mut attempts,
        &mut sink,
        &mut recovery,
    )
    .expect("maximum provider output reaches durable terminal recovery");

    assert!(execution.failed);
    assert!(matches!(
        execution.terminal_error,
        Some(RuntimeError::Protocol(ref message)) if message.contains("provider result is invalid")
    ));
    assert_eq!(attempts.results.len(), 1);
    assert_eq!(attempts.results[0].2, "completed");
    assert_eq!(
        sink.0.last().map(|event| event.event_type),
        Some(EventType::SessionFailed)
    );
}
