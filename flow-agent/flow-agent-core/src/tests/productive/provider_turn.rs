use super::super::test_support::workspace_copy;
use super::support::{
    DefinitiveFailureProvider, FailingRecoveryBoundary, FakeProvider, FakeToolExecutionFault,
    FakeToolExecutor, MemoryAttempts, MemorySink, ReplyInvalidProvider, ScriptedProvider,
    UnsupportedToolExecutor, assert_attempt_result, assert_terminal_error_contains, count_events,
    disabled_smoke_productive_execution_fixture, event_of, execute_failing_recovery_case,
    execute_scripted_productive_case_with_tools, has_event,
    load_productive_execution_fixture_for_flow, single_tool_provider_turn,
    smoke_productive_execution_fixture, string_provider_turn,
};
use crate::runtime::{
    context::{CONTEXT_SAFETY_MARGIN, ContextHistory, ContextModelProfile},
    execution_plan::RuntimeExecution,
    openai_codex::{ProviderToolCall, ProviderTurn, derive_prompt_cache_key},
    productive::{
        ProductiveExecution, ProductiveProvider, execute_productive_flow,
        execute_productive_flow_with_tool_executor,
    },
    run_attempts::{RunAttemptKind, RunAttemptOutcome},
    tool_runner::{ToolExecutionOutcome, ToolTerminalClassification},
    types::{HumanFailureStatus, RuntimeError},
    validate::validate_protocol_jsonl_text,
};
use proto::{EventEnvelope, EventType};
use std::path::Path;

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
fn productive_tool_preflight_rejects_fixture_only_commands_before_provider_dispatch() {
    let workspace = workspace_copy("negative");
    let fixture = load_productive_execution_fixture_for_flow(&workspace, "negative-write");
    let flow = fixture
        .registry
        .flow_block("negative-write")
        .expect("root Flow");
    let mut provider = FakeProvider::default();
    let mut attempts = MemoryAttempts::default();
    let mut sink = MemorySink::default();
    let mut tools = FakeToolExecutor::default();

    let error = execute_productive_flow_with_tool_executor(
        fixture.execution(flow, "productive-fixture-only-command"),
        &mut provider,
        &mut attempts,
        &mut sink,
        &mut tools,
    )
    .expect_err("fixture-only commands must fail before productive dispatch");

    assert!(error.to_string().contains("fixture-only"));
    assert!(provider.bodies.is_empty());
    assert!(attempts.intents.is_empty());
    assert!(sink.0.is_empty());
    assert!(tools.invocations.is_empty());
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
fn productive_provider_call_ids_are_unique_across_the_run() {
    let (execution, provider, attempts, sink, tools) = execute_scripted_productive_case_with_tools(
        "productive-repeated-tool-call",
        [
            single_tool_provider_turn("response-first", "call-repeated"),
            single_tool_provider_turn("response-repeated", "call-repeated"),
        ],
        |_| {},
    )
    .expect("a repeated provider call id becomes a typed failed run");
    assert!(execution.failed);
    assert_terminal_error_contains(&execution, "repeated Tool call id");
    assert_eq!(provider.bodies.len(), 2);
    assert_eq!(attempts.intents.len(), 3);
    assert_eq!(tools.invocations.len(), 1, "the repeated call is not rerun");
    assert_eq!(sink.0.last().unwrap().event_type, EventType::SessionFailed);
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

fn prior_answer_history() -> ContextHistory {
    let mut history = ContextHistory::default();
    history.record(&EventEnvelope::new(
        "prior-delta",
        EventType::MessageDelta,
        "prior-run",
        1,
        "2026-07-30T12:00:00Z",
        "flow-agent-cli",
        serde_json::json!({
            "content_delta": "prior answer",
            "message_id": "prior-message",
            "role": "assistant",
        }),
    ));
    history.record(&EventEnvelope::new(
        "prior-completed",
        EventType::MessageCompleted,
        "prior-run",
        2,
        "2026-07-30T12:00:01Z",
        "flow-agent-cli",
        serde_json::json!({"message_id": "prior-message", "role": "assistant"}),
    ));
    history
}

#[test]
fn productive_leaf_dispatches_once_and_commits_its_typed_result() {
    let (_workspace, fixture) = disabled_smoke_productive_execution_fixture();
    let flow = fixture.smoke_flow();
    let mut provider = FakeProvider::default();
    let mut attempts = MemoryAttempts::default();
    let mut sink = MemorySink::default();
    let execution = execute_productive_flow(
        ProductiveExecution {
            prior_history: prior_answer_history(),
            agent_instructions: "Agent guidance.",
            ..fixture.execution(flow, "productive-fixture")
        },
        &mut provider,
        &mut attempts,
        &mut sink,
    )
    .expect("productive execution");

    assert!(!execution.failed, "{:?}", execution.terminal_error);
    assert_eq!(provider.bodies.len(), 1);
    assert_eq!(provider.bodies[0]["model"], "gpt-fixture");
    assert_eq!(
        provider.bodies[0]["prompt_cache_key"],
        derive_prompt_cache_key("conversation", "gpt-fixture")
    );
    assert!(
        provider.bodies[0].to_string().contains("prior answer"),
        "the selected conversation ancestry must seed the next provider context"
    );
    assert_eq!(attempts.intents.len(), 1);
    assert_eq!(attempts.results.len(), 1);
    assert_eq!(attempts.intents[0].0, RunAttemptKind::Provider);
    assert_eq!(attempts.results[0].2, "completed");
    let completed = event_of(&sink.0, EventType::PhaseCompleted);
    assert_eq!(
        completed.payload["result"],
        serde_json::json!({"type":"string","value":"productive"})
    );
    assert_eq!(
        sink.0.last().unwrap().event_type,
        EventType::SessionCompleted
    );
    let durable_text = sink
        .0
        .iter()
        .map(|event| event.canonical_jsonl().expect("event JSON"))
        .collect::<String>();
    assert!(!durable_text.contains("secret-access"));
    assert!(!durable_text.contains("secret-refresh"));
    assert!(!durable_text.contains("secret-account"));
}

#[test]
fn productive_leaf_runs_only_provider_requested_phase_tools_and_returns_the_result() {
    let (_workspace, fixture) = smoke_productive_execution_fixture();
    let flow = fixture.smoke_flow();
    let call_items = ["call-1", "call-2"].map(|call_id| {
        serde_json::json!({
            "arguments": "{}",
            "call_id": call_id,
            "name": "echo",
            "type": "function_call",
        })
    });
    let mut provider = ScriptedProvider::new([
        ProviderTurn {
            token_usage: None,
            response_id: "response-tool".to_owned(),
            output_text: String::new(),
            retained_items: call_items.to_vec(),
            tool_calls: ["call-1", "call-2"]
                .map(|call_id| tool_call(call_id, "echo", "{}"))
                .to_vec(),
        },
        ProviderTurn {
            token_usage: None,
            response_id: "response-final".to_owned(),
            output_text: "{\"type\":\"string\",\"value\":\"after-tool\"}".to_owned(),
            retained_items: vec![serde_json::json!({
                "content": [],
                "id": "message-final",
                "role": "assistant",
                "type": "message"
            })],
            tool_calls: Vec::new(),
        },
    ]);
    let mut attempts = MemoryAttempts::default();
    let mut sink = MemorySink::default();
    let mut tools = FakeToolExecutor::default();
    let execution = execute_productive_flow_with_tool_executor(
        ProductiveExecution {
            agent_instructions: "Agent guidance.",
            ..fixture.execution(flow, "productive-tool-fixture")
        },
        &mut provider,
        &mut attempts,
        &mut sink,
        &mut tools,
    )
    .expect("productive Tool execution");

    assert!(!execution.failed);
    assert_eq!(tools.invocations.len(), 2);
    assert!(
        tools
            .invocations
            .iter()
            .all(|invocation| invocation.executable == "/bin/echo")
    );
    assert_eq!(provider.bodies.len(), 2);
    for output in &provider.bodies[1]["input"]
        .as_array()
        .expect("provider input")[2..=3]
    {
        assert_eq!(output["type"], "function_call_output");
        assert!(
            output["output"]
                .as_str()
                .is_some_and(|value| value.contains("flow-tool-result-v0"))
        );
    }
    assert_eq!(attempts.intents.len(), 4);
    assert_eq!(attempts.intents[1].0, RunAttemptKind::Tool);
    assert_eq!(attempts.intents[2].0, RunAttemptKind::Tool);
    let tool_started = sink
        .0
        .iter()
        .filter(|event| event.event_type == EventType::ToolStarted)
        .collect::<Vec<_>>();
    assert_eq!(tool_started.len(), 2);
    assert_eq!(
        tool_started[0].payload["attempt_id"].as_str(),
        Some(attempts.intents[1].1.as_str())
    );
    assert_eq!(
        tool_started[1].payload["attempt_id"].as_str(),
        Some(attempts.intents[2].1.as_str())
    );
    assert_eq!(count_events(&sink.0, EventType::ToolCompleted), 2);
    let durable_text = sink
        .0
        .iter()
        .map(|event| event.canonical_jsonl().expect("event JSON"))
        .collect::<String>();
    validate_protocol_jsonl_text(Path::new("productive-repeated-tool.jsonl"), &durable_text)
        .expect("repeated productive Tool calls remain protocol-valid");
    let completed = event_of(&sink.0, EventType::PhaseCompleted);
    assert_eq!(
        completed.payload["result"],
        serde_json::json!({"type":"string","value":"after-tool"})
    );
}

#[test]
fn productive_provider_turn_rejects_retained_input_that_exceeds_the_model_budget() {
    let (_workspace, fixture) = smoke_productive_execution_fixture();
    let flow = fixture.smoke_flow();
    let turn = ProviderTurn {
        token_usage: None,
        response_id: "response-tool".to_owned(),
        output_text: String::new(),
        retained_items: vec![serde_json::json!({
            "content": [{"text": "x".repeat(20 * 1024), "type": "output_text"}],
            "id": "message-retained",
            "role": "assistant",
            "type": "message",
        })],
        tool_calls: vec![tool_call("call-1", "echo", "{}")],
    };
    let mut provider = ScriptedProvider::new([
        turn,
        string_provider_turn("response-must-not-run", "must-not-run"),
    ]);
    let mut attempts = MemoryAttempts::default();
    let mut sink = MemorySink::default();
    let mut tools = FakeToolExecutor::default();
    let execution = execute_productive_flow_with_tool_executor(
        ProductiveExecution {
            model_profile: ContextModelProfile {
                context_limit: 24 * 1024,
                id: "provider-request-budget-test-v0",
                output_reserve: 4 * 1024,
                safety_margin: CONTEXT_SAFETY_MARGIN,
            },
            ..fixture.execution(flow, "provider-request-budget-fixture")
        },
        &mut provider,
        &mut attempts,
        &mut sink,
        &mut tools,
    )
    .expect("runtime records the rejected execution");

    assert!(execution.failed);
    assert_terminal_error_contains(&execution, "context_budget_exceeded");
    assert_eq!(provider.bodies.len(), 1, "no over-budget provider dispatch");
    assert_eq!(tools.invocations.len(), 1, "the first Tool remains durable");
    let Some(RuntimeError::ContextBudgetExceeded {
        input_budget_tokens,
        required_bytes,
    }) = execution.terminal_error.as_ref()
    else {
        panic!("the retained input must fail at the model budget boundary");
    };
    let error = event_of(&sink.0, EventType::Error);
    assert_eq!(
        error.payload,
        serde_json::json!({
            "code": "context_budget_exceeded",
            "message": "mandatory context exceeds the model input budget",
            "data": {
                "input_budget_tokens": input_budget_tokens,
                "required_bytes": required_bytes,
            },
        })
    );
    for (event_type, reason_key) in [
        (EventType::PhaseFailed, "error"),
        (EventType::FlowFailed, "error"),
        (EventType::SessionFailed, "reason"),
    ] {
        let terminal = sink
            .0
            .iter()
            .find(|event| event.event_type == event_type)
            .expect("the active execution boundary closes with a failure");
        assert_eq!(terminal.payload[reason_key], "context_budget_exceeded");
    }
    let mut replay_status = HumanFailureStatus::default();
    for event in &sink.0 {
        replay_status.observe(event);
    }
    assert_eq!(
        replay_status.status(),
        Some("failed (context_budget_exceeded): mandatory context exceeds the model input budget")
    );
}

#[test]
fn productive_failed_tool_closes_the_active_execution_without_another_provider_turn() {
    let (execution, provider, _, sink, tools) = execute_scripted_productive_case_with_tools(
        "productive-failed-tool-fixture",
        [
            single_tool_provider_turn("response-tool", "call-1"),
            string_provider_turn("response-after-failure", "must-not-run"),
        ],
        |tools| {
            tools.outcome = ToolExecutionOutcome {
                status: RunAttemptOutcome::Failed,
                classification: Some(ToolTerminalClassification::NonzeroExit),
                exit_code: Some(1),
                stdout: Vec::new(),
                stderr: b"failed\n".to_vec(),
            }
        },
    )
    .expect("Tool failure is represented by terminal events");

    assert!(execution.failed);
    assert_eq!(tools.invocations.len(), 1);
    assert_eq!(
        provider.bodies.len(),
        1,
        "provider must not receive Tool failure output"
    );
    assert!(has_event(&sink.0, EventType::ToolFailed));
    for event_type in [
        EventType::PhaseFailed,
        EventType::FlowFailed,
        EventType::SessionFailed,
    ] {
        assert_eq!(
            count_events(&sink.0, event_type),
            1,
            "each enclosing scope must fail exactly once"
        );
    }
    assert!(!has_event(&sink.0, EventType::PhaseCompleted));
    assert!(!has_event(&sink.0, EventType::FlowCompleted));
    assert!(!has_event(&sink.0, EventType::SessionCompleted));
}

fn run_failing_provider<P: ProductiveProvider>(
    provider: &mut P,
) -> (RuntimeExecution, MemoryAttempts, MemorySink) {
    let (_workspace, fixture) = disabled_smoke_productive_execution_fixture();
    let mut attempts = MemoryAttempts::default();
    let mut sink = MemorySink::default();
    let execution = execute_productive_flow(
        ProductiveExecution {
            agent_instructions: "Agent guidance.",
            ..fixture.execution(fixture.smoke_flow(), "provider-failure-fixture")
        },
        provider,
        &mut attempts,
        &mut sink,
    )
    .expect("a definitive provider failure closes the session");
    (execution, attempts, sink)
}

#[test]
fn definitive_provider_failures_are_terminal_never_retried_and_persist_their_message() {
    let call = || {
        serde_json::json!({
            "type":"response.output_item.done",
            "item":{"type":"function_call","call_id":"call-1","name":"inspect","arguments":"{}"}
        })
    };
    let mut reply_invalid = ReplyInvalidProvider {
        bodies: Vec::new(),
        events: vec![
            call(),
            call(),
            serde_json::json!({"type":"response.completed","response":{"id":"resp-1"}}),
        ],
    };
    let mut capacity = DefinitiveFailureProvider { bodies: Vec::new() };
    let runs = [
        (
            run_failing_provider(&mut reply_invalid),
            "provider_reply_invalid",
            serde_json::json!({
                "message": "Flow Agent rejected the provider reply: response repeated function call id call-1",
                "schema": "flow-provider-reply-invalid-v0",
            }),
            None,
        ),
        (
            run_failing_provider(&mut capacity),
            "provider_error",
            serde_json::json!({
                "http_status": 429,
                "message": "provider capacity exhausted",
                "schema": "flow-provider-error-v0",
            }),
            Some("provider_error (HTTP 429): provider capacity exhausted"),
        ),
    ];
    let dispatches = (reply_invalid.bodies.len(), capacity.bodies.len());
    assert_eq!(dispatches, (1, 1), "a definitive failure is never retried");

    for ((execution, attempts, sink), classification, durable_output, terminal) in runs {
        assert!(execution.failed);
        assert_eq!(attempts.results.len(), 1);
        let failed = (RunAttemptKind::Provider, "failed", Some(classification));
        assert_attempt_result(&attempts, 0, failed);
        assert_eq!(attempts.durable_outputs, vec![Some(durable_output)]);
        let error_event = event_of(&sink.0, EventType::Error);
        assert_eq!(error_event.payload["code"], classification);
        if let Some(terminal) = terminal {
            assert_eq!(
                error_event.payload["message"],
                "provider capacity exhausted"
            );
            assert_eq!(
                execution.terminal_error.map(|error| error.to_string()),
                Some(terminal.to_owned())
            );
        }
    }
}
