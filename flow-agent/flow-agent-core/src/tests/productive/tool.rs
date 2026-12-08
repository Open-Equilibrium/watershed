use super::support::{
    DefaultRecovery, ObjectRecovery, event_of, execute_scripted_productive_case_with_tools,
    fake_tool_attempt_output, has_event, recovered_attempt, single_tool_provider_turn,
};
use crate::runtime::{
    productive::{recovered_tool_terminal, recovered_tool_value, tool_result_value},
    run_attempts::{RunAttemptKind, RunAttemptOutcome, RunAttemptResult},
    tool_runner::{ToolExecutionOutcome, ToolTerminalClassification},
    types::RuntimeError,
};
use proto::EventType;

fn completed_tool_attempt(
    exit_code: Option<i32>,
    durable_output: Option<serde_json::Value>,
) -> RunAttemptResult {
    recovered_attempt(
        RunAttemptKind::Tool,
        RunAttemptOutcome::Completed,
        None,
        exit_code,
        durable_output,
    )
}

#[test]
fn recovered_tool_results_enforce_terminal_matrix_and_stream_caps() {
    for (outcome, classification) in [
        (
            ToolExecutionOutcome {
                status: RunAttemptOutcome::Completed,
                classification: None,
                exit_code: Some(7),
                stdout: Vec::new(),
                stderr: Vec::new(),
            },
            None,
        ),
        (
            ToolExecutionOutcome {
                status: RunAttemptOutcome::TimedOut,
                classification: Some(ToolTerminalClassification::ToolTimedOut),
                exit_code: Some(7),
                stdout: Vec::new(),
                stderr: Vec::new(),
            },
            Some("tool_timed_out"),
        ),
        (
            ToolExecutionOutcome {
                status: RunAttemptOutcome::Failed,
                classification: Some(ToolTerminalClassification::ReconciledFailure),
                exit_code: None,
                stdout: Vec::new(),
                stderr: Vec::new(),
            },
            Some("unknown_failure"),
        ),
    ] {
        let durable = tool_result_value(&outcome).expect("invalid terminal fixture serializes");
        let result = recovered_attempt(
            RunAttemptKind::Tool,
            outcome.status,
            classification,
            outcome.exit_code,
            Some(fake_tool_attempt_output(
                serde_json::to_value(durable.value).expect("Tool value JSON"),
            )),
        );

        assert!(
            recovered_tool_terminal(&result).is_err(),
            "invalid terminal combination must be rejected: {result:?}"
        );
        assert!(
            recovered_tool_value(&result, &DefaultRecovery).is_err(),
            "invalid terminal value must be rejected before recovery: {result:?}"
        );
    }

    for (name, oversized) in [
        (
            "binary",
            vec![0xff; crate::runtime::tool_runner::MAX_TOOL_STREAM_BYTES + 1],
        ),
        (
            "UTF-8",
            vec![b'a'; crate::runtime::tool_runner::MAX_TOOL_STREAM_BYTES + 1],
        ),
    ] {
        let durable = tool_result_value(&ToolExecutionOutcome {
            status: RunAttemptOutcome::Completed,
            classification: None,
            exit_code: Some(0),
            stdout: oversized,
            stderr: Vec::new(),
        })
        .expect("oversized Tool stream serializes for recovery validation");
        assert_eq!(
            durable.objects.len(),
            1,
            "oversized {name} stream must use one session object"
        );
        let recovery = ObjectRecovery::from_objects(&durable.objects);
        let result = completed_tool_attempt(
            Some(0),
            Some(fake_tool_attempt_output(
                serde_json::to_value(durable.value).expect("Tool value JSON"),
            )),
        );
        let error = recovered_tool_value(&result, &recovery)
            .expect_err("recovered streams must retain the live 4 MiB per-stream cap");

        assert_eq!(
            error.to_string(),
            "recovered Tool result stdout exceeds the per-stream byte limit",
            "{name} stream must reach the dedicated recovery cap"
        );
    }
}

#[test]
fn process_cleanup_unknown_keeps_the_answer_records_the_mark_and_stops_the_run() {
    let (execution, provider, attempts, sink, tools) = execute_scripted_productive_case_with_tools(
        "tool-cleanup-unknown-fixture",
        [single_tool_provider_turn("response-tool", "call-tool")],
        |tools| tools.cleanup_unknown = true,
    )
    .expect("a recorded cleanup-unknown Tool closes the Run without a Protocol error");

    assert!(execution.failed);
    assert!(matches!(
        execution.terminal_error,
        Some(RuntimeError::ProcessCleanupUnknown)
    ));
    assert_eq!(tools.invocations.len(), 1);
    assert_eq!(
        provider.bodies.len(),
        1,
        "the Run stops before another turn"
    );
    assert_eq!(
        attempts.results[1].2, "completed",
        "the Executor's status is kept"
    );
    assert_eq!(attempts.results[1].3, None, "the Executor's answer is kept");
    let durable = attempts.durable_outputs[1]
        .as_ref()
        .expect("the Tool attempt keeps its durable output");
    assert_eq!(durable["schema"], "flow-tool-attempt-output-v2");
    assert_eq!(durable["process_cleanup_unknown"], true);
    assert!(
        has_event(&sink.0, EventType::ToolCompleted),
        "the Tool's answer is still reported"
    );
    let session_failed = event_of(&sink.0, EventType::SessionFailed);
    assert_eq!(session_failed.payload["reason"], "process_cleanup_unknown");
}

#[test]
fn recovered_tool_results_reject_semantically_inconsistent_durable_values() {
    let durable = tool_result_value(&ToolExecutionOutcome {
        status: RunAttemptOutcome::Completed,
        classification: None,
        exit_code: Some(0),
        stdout: b"stdout".to_vec(),
        stderr: b"stderr".to_vec(),
    })
    .expect("valid Tool result becomes durable");
    let valid_output = fake_tool_attempt_output(
        serde_json::to_value(durable.value).expect("Tool value serializes"),
    );
    type Mutation = fn(&mut serde_json::Value);
    let cases: [(&str, Mutation, &str); 7] = [
        (
            "outer-schema",
            |output| output["schema"] = "wrong".into(),
            "unsupported schema",
        ),
        (
            "unexpected-field",
            |output| {
                output["tool_result"]["value"]["unexpected"] =
                    serde_json::json!({"type": "string", "value": "value"})
            },
            "invalid fields",
        ),
        (
            "inner-schema",
            |output| output["tool_result"]["value"]["schema"]["value"] = "wrong".into(),
            "unsupported schema",
        ),
        (
            "status",
            |output| output["tool_result"]["value"]["status"]["value"] = "failed".into(),
            "status does not match",
        ),
        (
            "stream",
            |output| {
                output["tool_result"]["value"]["stdout"] =
                    serde_json::json!({"type": "boolean", "value": true})
            },
            "stdout has an invalid value",
        ),
        (
            "exit-code",
            |output| output["tool_result"]["value"]["exit_code"]["value"] = "7".into(),
            "exit code does not match",
        ),
        (
            "canonical-integer",
            |output| output["tool_result"]["value"]["exit_code"]["value"] = "00".into(),
            "canonical decimal",
        ),
    ];

    for (label, mutate, expected) in cases {
        let mut output = valid_output.clone();
        mutate(&mut output);
        let result = completed_tool_attempt(Some(0), Some(output));

        let error = recovered_tool_value(&result, &DefaultRecovery)
            .expect_err("inconsistent recovered Tool result must fail closed");
        assert!(error.to_string().contains(expected), "{label}: {error}");
    }

    let error = recovered_tool_value(&completed_tool_attempt(Some(0), None), &DefaultRecovery)
        .expect_err("a recovered Tool result requires durable output");
    assert!(error.to_string().contains("has no durable output"));

    let non_map = completed_tool_attempt(
        Some(0),
        Some(fake_tool_attempt_output(serde_json::json!({
            "type": "string", "value": "not a map"
        }))),
    );
    let error = recovered_tool_value(&non_map, &DefaultRecovery)
        .expect_err("a recovered Tool result requires a map envelope");
    assert!(error.to_string().contains("must be a map envelope"));
}
