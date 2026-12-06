use crate::{
    runtime::{
        productive::execute_productive_flow_with_tool_executor,
        run_attempts::{RunAttemptKind, RunAttemptOutcome},
        tool_runner::{ToolExecutionOutcome, ToolTerminalClassification},
        types::{CANCELLED_REASON, RUNTIME_ERROR_REASON},
    },
    tests::{
        productive::support::{
            FakeToolExecutionFault, FakeToolExecutor, InterruptingSink, MemoryAttempts,
            ScriptedProvider, assert_attempt_result, assert_cancelled_attempt,
            assert_cancelled_failure, assert_controlled_cancellation_lifecycle, event_of,
            execute_scripted_productive_case_with_tools, has_event, single_tool_provider_turn,
            smoke_productive_execution_fixture,
        },
        support::run_isolated_test,
    },
};
use proto::EventType;

#[test]
fn cancelled_tool_attempt_records_the_stage_it_reached() {
    if run_isolated_test("WATERSHED_TOOL_STAGE_CANCELLATION_CHILD") {
        return;
    }

    for (name, fault, stage, expect_tool_started) in [
        ("started", FakeToolExecutionFault::None, "started", true),
        (
            "preflight",
            FakeToolExecutionFault::PreflightInterrupted,
            "preflight",
            false,
        ),
    ] {
        crate::begin_productive_operation().expect("Tool operation begins");
        let (_workspace, fixture) = smoke_productive_execution_fixture();
        let mut provider = ScriptedProvider::new([single_tool_provider_turn("response", name)]);
        let mut attempts = MemoryAttempts::default();
        let mut sink = InterruptingSink {
            action: None,
            events: Vec::new(),
            trigger: EventType::ToolStarted,
        };
        let mut tools = FakeToolExecutor {
            fault,
            ..FakeToolExecutor::default()
        };

        let execution = execute_productive_flow_with_tool_executor(
            fixture.execution(fixture.smoke_flow(), name),
            &mut provider,
            &mut attempts,
            &mut sink,
            &mut tools,
        )
        .expect("cancellation closes the lifecycle");
        crate::settle_productive_operation();

        assert_cancelled_failure(&execution);
        assert_eq!((tools.preflights, tools.invocations.len()), (1, 0));
        assert_eq!(attempts.results.len(), 2, "{name}");
        assert_cancelled_attempt(&attempts, 1, RunAttemptKind::Tool);
        assert_eq!(
            attempts.durable_outputs[1],
            Some(serde_json::json!({"schema": "flow-attempt-cancelled-v1", "stage": stage})),
            "{name}: the cancelled stage stays reconstructable"
        );
        assert_eq!(
            has_event(&sink.events, EventType::ToolStarted),
            expect_tool_started,
            "{name}"
        );
        assert_controlled_cancellation_lifecycle(&sink.events);
    }
}

#[test]
fn cancellation_preserves_bounded_tool_cleanup_failures_and_evidence() {
    if run_isolated_test("WATERSHED_TOOL_CLEANUP_CANCELLATION_CHILD") {
        return;
    }

    for classification in [
        ToolTerminalClassification::OutputCollectorFailed,
        ToolTerminalClassification::OutputDrainTimeout,
        ToolTerminalClassification::StdoutCapExceeded,
        ToolTerminalClassification::StderrCapExceeded,
        ToolTerminalClassification::StdoutStderrCapExceeded,
    ] {
        let name = classification.as_str();
        crate::begin_productive_operation().expect("Tool operation begins");
        let (execution, _, attempts, sink, tools) = execute_scripted_productive_case_with_tools(
            "tool-cleanup-cancellation",
            [single_tool_provider_turn("response", "call")],
            |tools| {
                tools.cancel_before_outcome = true;
                tools.outcome = ToolExecutionOutcome {
                    status: RunAttemptOutcome::Failed,
                    classification: Some(classification),
                    exit_code: None,
                    stdout: b"cleanup-stdout\n".to_vec(),
                    stderr: b"cleanup-stderr\n".to_vec(),
                };
            },
        )
        .expect("bounded Tool cleanup failure remains a controlled cancelled run");
        crate::settle_productive_operation();

        assert_cancelled_failure(&execution);
        assert_eq!(tools.invocations.len(), 1, "{name}");
        assert_eq!(attempts.results.len(), 2, "{name}");
        assert_attempt_result(&attempts, 1, (RunAttemptKind::Tool, "failed", Some(name)));
        let output = attempts.durable_outputs[1].as_ref().unwrap();
        for (field, expected) in [
            ("status", "failed"),
            ("stdout", "cleanup-stdout\n"),
            ("stderr", "cleanup-stderr\n"),
        ] {
            assert_eq!(output["tool_result"]["value"][field]["value"], expected);
        }
        for (event_type, field, expected) in [
            (EventType::ToolFailed, "error", name),
            (EventType::PhaseFailed, "error", RUNTIME_ERROR_REASON),
            (EventType::FlowFailed, "error", RUNTIME_ERROR_REASON),
            (EventType::Error, "code", RUNTIME_ERROR_REASON),
            (EventType::SessionFailed, "reason", CANCELLED_REASON),
        ] {
            assert_eq!(event_of(&sink.0, event_type).payload[field], expected);
        }
        assert!(!sink.0.iter().any(|event| {
            matches!(
                event.event_type,
                EventType::PhaseCompleted | EventType::FlowCompleted | EventType::SessionCompleted
            )
        }));
    }
}
