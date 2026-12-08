use crate::{
    runtime::{
        productive::execute_productive_flow_with_tool_executor, run_attempts::RunAttemptKind,
    },
    tests::{
        productive::support::{
            FakeToolExecutionFault, FakeToolExecutor, InterruptingSink, MemoryAttempts,
            ScriptedProvider, assert_cancelled_attempt, assert_cancelled_failure,
            assert_controlled_cancellation_lifecycle, has_event, single_tool_provider_turn,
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
