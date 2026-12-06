mod resume;
mod tool;

use super::super::support::run_isolated_test;
use super::support::{
    CompletionBoundaryRecordingRecovery, DefinitiveFailureProvider, FakeProvider, FakeToolExecutor,
    InterruptingSink, MemoryAttempts, MemorySink, ScriptedProvider, assert_attempt_result,
    assert_cancelled_attempt, assert_cancelled_failure, assert_controlled_cancellation_lifecycle,
    count_events, event_of, execute_scripted_productive_case_with_tools, has_event,
    run_scripted_productive_case, single_tool_provider_turn, smoke_productive_execution_fixture,
    string_provider_turn,
};
use crate::runtime::{
    context::ContextObject,
    productive::{
        MAX_MESSAGE_DELTA_UTF8_BYTES, ProductiveCompletionCommitPoint,
        execute_productive_flow_with_tool_executor, set_productive_completion_commit_observer,
        set_productive_result_persist_observer,
    },
    run_attempts::{
        ProductiveAttemptLog, RunAttemptIntent, RunAttemptKind, RunAttemptOutcome, RunAttemptResult,
    },
    types::{CANCELLED_REASON, RUNTIME_ERROR_REASON, RuntimeError},
};
use proto::EventType;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
struct InterruptingFailureAttempts {
    inner: MemoryAttempts,
    action: Option<crate::ProductiveInterruptAction>,
}

impl ProductiveAttemptLog for InterruptingFailureAttempts {
    fn persist_objects(&mut self, objects: &[ContextObject]) -> Result<(), RuntimeError> {
        self.inner.persist_objects(objects)
    }

    fn intent(&mut self, intent: &RunAttemptIntent) -> Result<(), RuntimeError> {
        self.inner.intent(intent)
    }

    fn terminal(&mut self, result: &RunAttemptResult) -> Result<(), RuntimeError> {
        if result.outcome == RunAttemptOutcome::Failed {
            self.action = Some(crate::request_productive_interrupt());
        }
        self.inner.terminal(result)
    }
}

#[test]
fn cancellation_atomically_precedes_each_productive_completion_commit() {
    if run_isolated_test("WATERSHED_COMPLETION_COMMIT_CANCELLATION_CHILD") {
        return;
    }

    let mut violations = Vec::new();
    for point in [
        ProductiveCompletionCommitPoint::PhaseRecovery,
        ProductiveCompletionCommitPoint::PhaseEvent,
        ProductiveCompletionCommitPoint::TransitionRecovery,
        ProductiveCompletionCommitPoint::FlowRecovery,
        ProductiveCompletionCommitPoint::FlowEvent,
    ] {
        crate::begin_productive_operation().expect("productive operation begins");
        let observed = std::sync::Arc::new(AtomicUsize::new(0));
        let observed_from_hook = std::sync::Arc::clone(&observed);
        set_productive_completion_commit_observer(point, move || {
            observed_from_hook.fetch_add(1, Ordering::Relaxed);
            assert_eq!(
                crate::request_productive_interrupt(),
                crate::ProductiveInterruptAction::Cancel
            );
        });
        let mut recovery = CompletionBoundaryRecordingRecovery::default();
        let run = run_scripted_productive_case(
            "completion-commit-cancellation",
            [string_provider_turn("response", "done")],
            |_| {},
            &mut recovery,
        );
        let execution = run.result.expect("cancellation closes the lifecycle");
        assert!(!crate::settle_productive_operation());

        if observed.load(Ordering::Relaxed) != 1 {
            violations.push(format!("missed {point:?}"));
        }
        if !execution.failed {
            violations.push(format!("{point:?} did not cancel the execution"));
        }
        let commit_survived_cancellation = match point {
            ProductiveCompletionCommitPoint::PhaseRecovery
            | ProductiveCompletionCommitPoint::TransitionRecovery
            | ProductiveCompletionCommitPoint::FlowRecovery => recovery.commits.contains(&point),
            ProductiveCompletionCommitPoint::PhaseEvent => {
                has_event(&run.sink.0, EventType::PhaseCompleted)
            }
            ProductiveCompletionCommitPoint::FlowEvent => {
                has_event(&run.sink.0, EventType::FlowCompleted)
            }
        };
        if commit_survived_cancellation {
            violations.push(format!(
                "cancellation won before {point:?}, but it committed"
            ));
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("; "));
}

#[test]
fn cancellation_during_response_persistence_stops_before_completion_boundaries() {
    if run_isolated_test("WATERSHED_RESPONSE_PERSISTENCE_CANCELLATION_CHILD") {
        return;
    }

    let output_text = "x".repeat(MAX_MESSAGE_DELTA_UTF8_BYTES + 1);
    let mut turn = string_provider_turn("response-partial-cancellation", "");
    turn.output_text = output_text.clone();
    let mut provider = ScriptedProvider::new([turn]);
    let (_workspace, fixture) = smoke_productive_execution_fixture();
    let mut sink = InterruptingSink {
        action: None,
        events: Vec::new(),
        trigger: EventType::MessageDelta,
    };
    crate::begin_productive_operation().expect("productive operation begins");
    let execution = execute_productive_flow_with_tool_executor(
        fixture.execution(fixture.smoke_flow(), "response-persistence-cancellation"),
        &mut provider,
        &mut MemoryAttempts::default(),
        &mut sink,
        &mut FakeToolExecutor::default(),
    )
    .expect("terminal race becomes one durable lifecycle");
    crate::settle_productive_operation();

    assert!(execution.failed);
    assert_eq!(sink.action, Some(crate::ProductiveInterruptAction::Cancel));
    assert_eq!(provider.bodies.len(), 1);
    let committed_content = sink
        .events
        .iter()
        .filter(|event| event.event_type == EventType::MessageDelta)
        .filter_map(|event| event.payload["content_delta"].as_str())
        .collect::<String>();
    assert_eq!(
        committed_content, output_text,
        "a durable provider turn must finish publishing before cancellation cleanup"
    );
    assert_eq!(
        count_events(&sink.events, EventType::MessageCompleted),
        1,
        "only a fully published message may become completed conversation context"
    );
    assert!(!sink.events.iter().any(|event| {
        matches!(
            event.event_type,
            EventType::PhaseCompleted
                | EventType::FlowCompleted
                | EventType::ToolStarted
                | EventType::ToolCompleted
        )
    }));
    assert_controlled_cancellation_lifecycle(&sink.events);
}

#[test]
fn provider_cancellation_persists_a_cancelled_attempt_and_lifecycle() {
    if run_isolated_test("WATERSHED_PROVIDER_CANCELLATION_CHILD") {
        return;
    }

    for (cancel, error_after_interrupt, cancel_after_response) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        crate::begin_productive_operation().expect("productive operation begins");
        let (_workspace, fixture) = smoke_productive_execution_fixture();
        let mut provider = FakeProvider {
            cancel,
            error_after_interrupt,
            cancel_after_response,
            ..FakeProvider::default()
        };
        let mut attempts = MemoryAttempts::default();
        let mut sink = MemorySink::default();
        let mut tools = FakeToolExecutor::default();
        let execution = execute_productive_flow_with_tool_executor(
            fixture.execution(fixture.smoke_flow(), "provider-cancellation"),
            &mut provider,
            &mut attempts,
            &mut sink,
            &mut tools,
        )
        .expect("controlled provider cancellation becomes a terminal failed run");
        crate::settle_productive_operation();

        assert_cancelled_failure(&execution);
        assert_eq!(provider.bodies.len(), 1);
        assert_eq!(attempts.intents.len(), 1);
        assert_eq!(attempts.results.len(), 1);
        assert_cancelled_attempt(&attempts, 0, RunAttemptKind::Provider);
        assert!(tools.invocations.is_empty());
        assert_controlled_cancellation_lifecycle(&sink.0);
    }
}

#[test]
fn definitive_provider_failure_linearizes_before_attempt_persistence() {
    if run_isolated_test("WATERSHED_PROVIDER_FAILURE_TERMINAL_CHILD") {
        return;
    }

    let (_workspace, fixture) = smoke_productive_execution_fixture();
    let mut attempts = InterruptingFailureAttempts::default();
    let mut sink = MemorySink::default();
    crate::begin_productive_operation().expect("productive operation begins");
    let execution = execute_productive_flow_with_tool_executor(
        fixture.execution(fixture.smoke_flow(), "provider-failure-terminal-race"),
        &mut DefinitiveFailureProvider { bodies: Vec::new() },
        &mut attempts,
        &mut sink,
        &mut FakeToolExecutor::default(),
    )
    .expect("definitive provider failure closes the lifecycle");
    let deferred = crate::settle_productive_operation();

    assert_eq!(
        attempts.action,
        Some(crate::ProductiveInterruptAction::Defer),
        "persisted results: {:?}; terminal error: {:?}",
        attempts.inner.results,
        execution.terminal_error
    );
    assert!(deferred);
    assert!(execution.failed);
    assert!(!matches!(
        execution.terminal_error,
        Some(RuntimeError::Cancelled)
    ));
    assert_eq!(attempts.inner.results.len(), 1);
    let failed = (RunAttemptKind::Provider, "failed", Some("provider_error"));
    assert_attempt_result(&attempts.inner, 0, failed);
    assert_eq!(count_events(&sink.0, EventType::SessionFailed), 1);
}

#[test]
fn cancellation_leaves_a_tool_without_terminal_evidence_uncertain() {
    if run_isolated_test("WATERSHED_EXTERNAL_ERROR_CANCELLATION_CHILD") {
        return;
    }

    crate::begin_productive_operation().expect("Tool operation begins");
    let (execution, _, attempts, sink, tools) = execute_scripted_productive_case_with_tools(
        "tool-error-cancellation-fixture",
        [single_tool_provider_turn("response", "call")],
        |tools| tools.error_after_interrupt = true,
    )
    .expect("Tool error after cancellation fails the run without inventing a terminal result");
    crate::settle_productive_operation();

    assert_cancelled_failure(&execution);
    assert_eq!(tools.invocations.len(), 1);
    assert_eq!(attempts.intents.len(), 2);
    assert_eq!(
        attempts.results.len(),
        1,
        "a dispatched Tool without terminal Executor evidence must remain uncertain"
    );
    assert_eq!(
        event_of(&sink.0, EventType::ToolFailed).payload["error"],
        RUNTIME_ERROR_REASON
    );
}

#[test]
fn cancellation_winning_a_successful_tool_result_persists_a_cancelled_attempt() {
    if run_isolated_test("WATERSHED_PROVIDER_RESPONSE_CANCELLATION_CHILD") {
        return;
    }

    crate::begin_productive_operation().expect("Tool operation begins");
    let (execution, _, attempts, sink, tools) = execute_scripted_productive_case_with_tools(
        "tool-success-cancellation-fixture",
        [single_tool_provider_turn("response", "call")],
        |tools| {
            tools.cancel_before_outcome = true;
            tools.outcome.stderr = b"tool-warning\n".to_vec();
        },
    )
    .expect("successful Tool result after cancellation becomes a terminal failed run");
    crate::settle_productive_operation();

    assert_cancelled_failure(&execution);
    assert_eq!(tools.invocations.len(), 1);
    assert_eq!(attempts.results.len(), 2);
    assert_cancelled_attempt(&attempts, 1, RunAttemptKind::Tool);
    let tool_result = &attempts.durable_outputs[1].as_ref().unwrap()["tool_result"]["value"];
    for (field, expected) in [
        ("status", CANCELLED_REASON),
        ("stdout", "tool-output\n"),
        ("stderr", "tool-warning\n"),
    ] {
        assert_eq!(tool_result[field]["value"], expected);
    }
    assert!(tool_result["exit_code"].is_null());
    assert_controlled_cancellation_lifecycle(&sink.0);
}

#[test]
fn cancellation_during_provider_and_tool_result_persistence_never_commits_completed_attempts() {
    if run_isolated_test("WATERSHED_RESULT_PERSISTENCE_CANCELLATION_CHILD") {
        return;
    }

    for (kind, turn, index) in [
        (RunAttemptKind::Provider, string_provider_turn("r", "x"), 0),
        (RunAttemptKind::Tool, single_tool_provider_turn("r", "c"), 1),
    ] {
        crate::begin_productive_operation().expect("productive operation begins");
        set_productive_result_persist_observer(kind, || {
            assert_eq!(
                crate::request_productive_interrupt(),
                crate::ProductiveInterruptAction::Cancel
            );
        });
        let (execution, _, attempts, sink, _) =
            execute_scripted_productive_case_with_tools("result-persist", [turn], |_| {})
                .expect("result persistence cancellation closes the lifecycle");
        crate::settle_productive_operation();

        assert!(execution.failed);
        assert_eq!(attempts.results.len(), index + 1);
        assert_cancelled_attempt(&attempts, index, kind);
        assert_controlled_cancellation_lifecycle(&sink.0);
    }
}
