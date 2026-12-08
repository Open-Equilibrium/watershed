use super::support::{
    FailingRecoveryBoundary, FakeProvider, FakeToolExecutionFault, MemoryAttempts, MemorySink,
    UnsupportedToolExecutor, assert_terminal_error_contains, execute_failing_recovery_case,
    execute_scripted_productive_case_with_tools, has_event, smoke_productive_execution_fixture,
};
use crate::runtime::{
    openai_codex::{ProviderToolCall, ProviderTurn},
    productive::execute_productive_flow_with_tool_executor,
};
use proto::EventType;

fn tool_call(call_id: &str, name: &str, arguments: &str) -> ProviderToolCall {
    ProviderToolCall {
        call_id: call_id.to_owned(),
        name: name.to_owned(),
        arguments: arguments.to_owned(),
    }
}

#[test]
fn productive_tool_preflight_rejects_an_executor_that_cannot_honor_the_flow_policy() {
    let (_workspace, fixture) = smoke_productive_execution_fixture();
    let flow = fixture.smoke_flow();
    let mut provider = FakeProvider::default();
    let mut attempts = MemoryAttempts::default();
    let mut sink = MemorySink::default();
    let mut tools = UnsupportedToolExecutor;

    let error = execute_productive_flow_with_tool_executor(
        fixture.execution(flow, "productive-unsupported-tools"),
        &mut provider,
        &mut attempts,
        &mut sink,
        &mut tools,
    )
    .expect_err("an unavailable productive Tool boundary fails before the run starts");

    assert!(error.to_string().contains("unavailable on this platform"));
    assert!(provider.bodies.is_empty());
    assert!(attempts.intents.is_empty());
    assert!(sink.0.is_empty());
}

#[test]
fn productive_tool_requests_are_rejected_before_any_tool_starts() {
    let valid = || tool_call("call-valid", "echo", "{}");
    let undeclared_argument = || {
        tool_call(
            "call-invalid-arguments",
            "echo",
            r#"{"unexpected":"value"}"#,
        )
    };
    let outside = || tool_call("call-outside", "undeclared-tool", "{}");
    for (index, (tool_calls, fault, expected)) in [
        (
            vec![outside()],
            FakeToolExecutionFault::None,
            "outside active Phase smoke",
        ),
        (
            vec![undeclared_argument()],
            FakeToolExecutionFault::None,
            "tool echo received undeclared parameter unexpected",
        ),
        (
            vec![valid(), outside()],
            FakeToolExecutionFault::None,
            "outside active Phase smoke",
        ),
        (
            vec![valid(), undeclared_argument()],
            FakeToolExecutionFault::None,
            "tool echo received undeclared parameter unexpected",
        ),
        (
            vec![valid(), valid()],
            FakeToolExecutionFault::None,
            "repeated Tool call id",
        ),
        (
            vec![valid()],
            FakeToolExecutionFault::PrepareError,
            "fixture Executor preparation failure",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let turn = ProviderTurn {
            token_usage: None,
            response_id: format!("response-invalid-tool-batch-{index}"),
            output_text: String::new(),
            retained_items: Vec::new(),
            tool_calls,
        };
        let (execution, provider, attempts, sink, tools) =
            execute_scripted_productive_case_with_tools(
                &format!("productive-invalid-tool-batch-{index}"),
                [turn],
                |tools| tools.fault = fault,
            )
            .expect("an invalid Tool batch becomes a typed failed run");

        assert!(execution.failed, "invalid batch {index}");
        assert_terminal_error_contains(&execution, expected);
        assert_eq!(provider.bodies.len(), 1, "invalid batch {index}");
        assert_eq!(attempts.intents.len(), 1, "invalid batch {index}");
        assert!(tools.invocations.is_empty(), "invalid batch {index}");
        assert!(!has_event(&sink.0, EventType::ToolStarted));
        assert_eq!(sink.0.last().unwrap().event_type, EventType::SessionFailed);
    }
}

#[test]
fn productive_recovery_boundary_failures_never_commit_past_the_failed_boundary() {
    for (boundary, final_event) in [
        (
            FailingRecoveryBoundary::RecordAttempt,
            EventType::PhaseEntered,
        ),
        (FailingRecoveryBoundary::Phase, EventType::MessageCompleted),
        (
            FailingRecoveryBoundary::Transition,
            EventType::PhaseCompleted,
        ),
        (FailingRecoveryBoundary::Flow, EventType::PhaseCompleted),
        (FailingRecoveryBoundary::Terminal, EventType::FlowCompleted),
    ] {
        let (result, sink) = execute_failing_recovery_case(
            "productive-recovery-boundary",
            boundary,
            "{\"type\":\"string\",\"value\":\"productive\"}",
        );
        let error = result.expect_err("recovery durability failure aborts directly");
        assert!(error.to_string().contains("recovery failure"), "{error}");
        assert_eq!(sink.0.last().unwrap().event_type, final_event);
        assert!(!has_event(&sink.0, EventType::FlowFailed));
        assert!(!has_event(&sink.0, EventType::SessionFailed));
    }

    let (result, sink) = execute_failing_recovery_case(
        "productive-failed-terminal-recovery",
        FailingRecoveryBoundary::Terminal,
        "{\"type\":\"boolean\",\"value\":true}",
    );
    let error = result.expect_err("failed terminal recovery aborts directly");
    assert!(error.to_string().contains("terminal recovery failure"));
    assert_eq!(sink.0.last().unwrap().event_type, EventType::FlowFailed);
    assert!(!has_event(&sink.0, EventType::SessionFailed));
    assert!(!has_event(&sink.0, EventType::SessionCompleted));
}
