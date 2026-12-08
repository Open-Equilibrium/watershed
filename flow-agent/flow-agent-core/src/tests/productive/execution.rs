use super::super::{support::write_registry_definition, test_support::workspace_copy};
use super::support::{
    FakeToolExecutionFault, InjectedAttemptRecovery, count_events, event_of,
    execute_scripted_productive_case_with_tools, run_scripted_productive_case,
    single_tool_provider_turn,
};
use crate::runtime::{
    run_attempts::{RunAttemptKind, RunAttemptOutcome},
    session::run_flow,
    types::{EmitMode, terminal_failure_reason},
    validate::validate_session_log_text,
};
use proto::EventType;

#[test]
fn productive_executor_boundary_failure_closes_tool_event_and_leaves_attempt_uncertain() {
    let (execution, provider, attempts, sink, tools) = execute_scripted_productive_case_with_tools(
        "productive-executor-boundary-failure",
        [single_tool_provider_turn("response", "call")],
        |tools| tools.fault = FakeToolExecutionFault::ExecutorError,
    )
    .expect("Executor failure remains a terminal failed session");

    assert!(execution.failed);
    assert_eq!(tools.invocations.len(), 1);
    assert_eq!(attempts.intents.len(), 2);
    assert_eq!(attempts.results.len(), 1);
    assert_eq!(attempts.intents[1].0, RunAttemptKind::Tool);
    assert_eq!(provider.bodies.len(), 1);
    assert!(
        attempts
            .results
            .iter()
            .all(|(kind, _, _, _)| *kind != RunAttemptKind::Tool),
        "untrusted Executor output must leave the Tool attempt uncertain"
    );
    let tool_failed = event_of(&sink.0, EventType::ToolFailed);
    assert_eq!(tool_failed.payload["error"], "runtime_error");
}

#[test]
fn productive_policy_rejection_precedes_tool_lifecycle_and_replays_without_start() {
    for (fault, error, stage, started) in [
        (
            FakeToolExecutionFault::PolicyRejected,
            "executor_policy_unsupported",
            "preflight",
            0,
        ),
        (
            FakeToolExecutionFault::PreflightError,
            "executor_invalid_response",
            "preflight",
            0,
        ),
        (
            FakeToolExecutionFault::StartedExecutorError,
            "flow_owned_write_protection_setup_failed",
            "started",
            1,
        ),
    ] {
        let (execution, _, attempts, sink, tools) = execute_scripted_productive_case_with_tools(
            "productive-definitive-executor-error",
            [single_tool_provider_turn("response", "call")],
            |tools| tools.fault = fault,
        )
        .expect("definitive Executor error closes the failed session");

        assert!(execution.failed);
        let result = attempts
            .terminal_results
            .iter()
            .find(|result| result.attempt_kind == RunAttemptKind::Tool)
            .expect("definitive Executor error settles the Tool attempt")
            .clone();
        assert_eq!(result.outcome, RunAttemptOutcome::Failed);
        assert_eq!(result.classification, None);
        assert_eq!(result.exit_code, None);
        assert_eq!(tools.preflights, 1);
        assert_eq!(
            result.durable_output,
            Some(serde_json::json!({
                "error": error,
                "schema": "flow-executor-stage-error-v0",
                "stage": stage,
            }))
        );
        assert_eq!(tools.invocations.len(), started);

        let mut recovery = InjectedAttemptRecovery::ToolResult(result);
        let resumed = run_scripted_productive_case(
            "productive-definitive-executor-error-resume",
            [single_tool_provider_turn("response", "call")],
            |_| {},
            &mut recovery,
        );
        let resumed_execution = resumed
            .result
            .expect("Resume replays the definitive Executor error");
        assert!(resumed_execution.failed);
        assert_eq!(resumed.tools.preflights, 0);
        assert!(resumed.tools.invocations.is_empty());
        for events in [&sink.0, &resumed.sink.0] {
            assert_eq!(count_events(events, EventType::ToolStarted), started);
            assert_eq!(count_events(events, EventType::ToolFailed), started);
            assert_eq!(count_events(events, EventType::ToolCompleted), 0);
        }
    }
}

#[test]
fn custom_composite_phase_loop_fails_closed_when_its_bound_is_exhausted() {
    let workspace = workspace_copy("smoke-flow");
    for (kind, id, source) in [
        (
            "phases",
            "always-true",
            "phase:\n  id: always-true\n  name: AlwaysTrue\n  instruction_refs: []\n  tool_refs: []\n  output:\n    type: boolean\n",
        ),
        (
            "phases",
            "bounded-composite",
            "phase:\n  id: bounded-composite\n  name: BoundedComposite\n  instruction_refs: []\n  tool_refs: []\n  phase_refs: [always-true]\n  output:\n    type: boolean\n  result_from: always-true\n  loop:\n    max_iterations: 2\n    until:\n      path: []\n      equals:\n        type: boolean\n        value: false\n",
        ),
        (
            "flows",
            "bounded-root",
            "flow:\n  id: bounded-root\n  name: BoundedRoot\n  phase_refs: [bounded-composite]\n",
        ),
    ] {
        write_registry_definition(&workspace, kind, id, source);
    }

    let output = run_flow(&workspace, "bounded-root", EmitMode::Jsonl)
        .expect("loop exhaustion is a typed failed run");
    let events =
        validate_session_log_text(&output.session_path, &output.session_id, &output.stdout)
            .expect("failed loop event stream validates");

    assert!(output.failed);
    assert_eq!(
        events
            .iter()
            .filter(|event| {
                event.event_type == EventType::PhaseEntered
                    && event.payload["phase_id"] == "bounded-composite"
            })
            .count(),
        2
    );
    for event_type in [
        EventType::PhaseFailed,
        EventType::FlowFailed,
        EventType::SessionFailed,
    ] {
        assert!(events.iter().any(|event| event.event_type == event_type));
    }
    assert_eq!(terminal_failure_reason(&events), Some("loop-limit-reached"));
}
