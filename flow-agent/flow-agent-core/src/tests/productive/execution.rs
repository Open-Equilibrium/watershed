use super::super::{support::write_registry_definition, test_support::workspace_copy};
use super::support::{
    FakeToolExecutionFault, FakeToolExecutor, InjectedAttemptRecovery, MemoryAttempts, MemorySink,
    ScriptedProvider, assert_terminal_error_contains, count_events,
    disabled_smoke_productive_execution_fixture, event_of,
    execute_scripted_productive_case_with_tools, load_productive_execution_fixture,
    run_scripted_productive_case, single_tool_provider_turn, smoke_productive_execution_fixture,
    string_provider_turn,
};
use crate::runtime::{
    context::ContextManifestCheckpoint,
    event_writer::RuntimeEventSink,
    oauth_credential::CredentialRecord,
    openai_codex::ProviderTurn,
    productive::{
        ProductiveExecution, execute_productive_flow, execute_productive_flow_with_tool_executor,
    },
    run_attempts::{RunAttemptKind, RunAttemptOutcome},
    session::run_flow,
    types::{EmitMode, RuntimeError, terminal_failure_reason},
    validate::validate_session_log_text,
};
use crate::tests::helpers::load_productive_execution_fixture_with_credential;
use proto::{EventEnvelope, EventType};
use std::{fs, path::Path};

struct ToolStartedRejectingEventSink;

impl RuntimeEventSink for ToolStartedRejectingEventSink {
    fn commit(
        &mut self,
        event: &EventEnvelope,
        _canonical_jsonl: &str,
        _context_manifest: Option<ContextManifestCheckpoint>,
    ) -> Result<(), RuntimeError> {
        if event.event_type == EventType::ToolStarted {
            return Err(RuntimeError::Protocol(
                "fixture ToolStarted commit rejected".to_owned(),
            ));
        }
        Ok(())
    }
}

#[test]
fn productive_tool_started_commit_failure_settles_without_dispatch() {
    let (_workspace, fixture) = smoke_productive_execution_fixture();
    let mut provider = ScriptedProvider::new([single_tool_provider_turn("response", "call")]);
    let mut attempts = MemoryAttempts::default();
    let mut tools = FakeToolExecutor::default();

    let error = execute_productive_flow_with_tool_executor(
        fixture.execution(
            fixture.smoke_flow(),
            "productive-tool-started-commit-failure",
        ),
        &mut provider,
        &mut attempts,
        &mut ToolStartedRejectingEventSink,
        &mut tools,
    )
    .expect_err("ToolStarted commit failure stops Productive execution");

    assert!(error.to_string().contains("ToolStarted commit rejected"));
    assert_eq!(tools.preflights, 1);
    assert!(tools.invocations.is_empty());
    let tool_intent = attempts
        .intents
        .iter()
        .find(|(kind, _, _)| *kind == RunAttemptKind::Tool)
        .expect("Tool intent is durable before ToolStarted");
    assert!(
        attempts.results.iter().all(|(kind, attempt_id, _, _)| {
            *kind != RunAttemptKind::Tool || attempt_id != &tool_intent.1
        }),
        "a failed ToolStarted commit leaves the never-started attempt uncertain"
    );
}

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

fn write_registry<P: AsRef<Path>, S: AsRef<[u8]>>(workspace: &Path, definitions: &[(P, S)]) {
    for (path, definition) in definitions {
        fs::write(workspace.join("registry").join(path), definition).expect("definition writes");
    }
}

fn string_phase(id: &str) -> (String, String) {
    (
        format!("phases/{id}.yaml"),
        format!(
            "phase:\n  id: {id}\n  name: {id}\n  instruction_refs: []\n  tool_refs: []\n  output:\n    type: string\n"
        ),
    )
}

#[test]
fn productive_composite_phase_loops_without_running_its_own_provider_turn() {
    let workspace = workspace_copy("smoke-flow");
    write_registry(
        &workspace,
        &[
            (
                "phases/smoke.yaml",
                "phase:\n  id: smoke\n  name: Smoke\n  instruction_refs: [say-smoke]\n  tool_refs: []\n  output:\n    type: boolean\n",
            ),
            (
                "phases/repeat-smoke.yaml",
                "phase:\n  id: repeat-smoke\n  name: RepeatSmoke\n  instruction_refs: []\n  tool_refs: []\n  phase_refs: [smoke]\n  output:\n    type: boolean\n  result_from: smoke\n  loop:\n    max_iterations: 2\n    until:\n      path: []\n      equals:\n        type: boolean\n        value: true\n",
            ),
            (
                "flows/smoke-flow.yaml",
                "flow:\n  id: smoke-flow\n  name: SmokeFlow\n  phase_refs: [repeat-smoke]\n",
            ),
        ],
    );
    let fixture = load_productive_execution_fixture(&workspace);
    let turn = |id: &str, value: bool| ProviderTurn {
        token_usage: None,
        response_id: id.to_owned(),
        output_text: format!("{{\"type\":\"boolean\",\"value\":{value}}}"),
        retained_items: vec![serde_json::json!({
            "content": [],
            "id": format!("message-{id}"),
            "role": "assistant",
            "type": "message"
        })],
        tool_calls: Vec::new(),
    };
    let mut provider = ScriptedProvider::new([turn("first", false), turn("second", true)]);
    let mut attempts = MemoryAttempts::default();
    let mut sink = MemorySink::default();

    let execution = execute_productive_flow(
        fixture.execution(fixture.smoke_flow(), "productive-loop-fixture"),
        &mut provider,
        &mut attempts,
        &mut sink,
    )
    .expect("productive loop execution");

    assert!(!execution.failed, "{:?}", execution.terminal_error);
    assert_eq!(provider.bodies.len(), 2, "only the leaf runs the provider");
    assert_eq!(attempts.intents.len(), 2);
    assert_eq!(
        count_events(&sink.0, EventType::PhaseEntered),
        4,
        "the composite and its leaf each run twice"
    );
}

#[test]
fn productive_transition_skips_a_phase_unless_the_composite_result_comes_from_it() {
    for (result_from, provider_turns) in [("finish", 2), ("selected", 1)] {
        let workspace = workspace_copy("smoke-flow");
        write_registry(
            &workspace,
            &[
                string_phase("start"),
                string_phase("selected"),
                string_phase("finish"),
                (
                    "phases/composite.yaml".to_owned(),
                    format!(
                        "phase:\n  id: composite\n  name: Composite\n  instruction_refs: []\n  tool_refs: []\n  phase_refs: [start, selected, finish]\n  output:\n    type: string\n  result_from: {result_from}\n  transitions:\n    - from_phase_ref: start\n      to_phase_ref: finish\n      when:\n        path: []\n        equals:\n          type: string\n          value: jump\n"
                    ),
                ),
                (
                    "flows/smoke-flow.yaml".to_owned(),
                    "flow:\n  id: smoke-flow\n  name: SmokeFlow\n  phase_refs: [composite]\n"
                        .to_owned(),
                ),
            ],
        );
        let fixture = load_productive_execution_fixture(&workspace);
        let mut provider = ScriptedProvider::new([
            string_provider_turn("response-start", "jump"),
            string_provider_turn("response-finish", "finished"),
        ]);
        let mut attempts = MemoryAttempts::default();
        let mut sink = MemorySink::default();

        let execution = execute_productive_flow(
            fixture.execution(fixture.smoke_flow(), "productive-transition-fixture"),
            &mut provider,
            &mut attempts,
            &mut sink,
        )
        .expect("composite execution ends");

        let skipped_result = result_from == "selected";
        assert_eq!(execution.failed, skipped_result, "{result_from}");
        if skipped_result {
            assert_terminal_error_contains(
                &execution,
                "composite Phase result_from selected was skipped by a Transition",
            );
        }
        assert_eq!(provider.bodies.len(), provider_turns, "{result_from}");
        assert!(!sink.0.iter().any(|event| {
            event.event_type == EventType::PhaseEntered && event.payload["phase_id"] == "selected"
        }));
    }
}

#[test]
fn productive_loop_exhaustion_fails_each_open_scope_once() {
    let workspace = workspace_copy("smoke-flow");
    fs::write(
        workspace.join("registry/phases/smoke.yaml"),
        "phase:\n  id: smoke\n  name: Smoke\n  instruction_refs: [say-smoke]\n  tool_refs: []\n  output:\n    type: boolean\n  loop:\n    max_iterations: 2\n    until:\n      path: []\n      equals:\n        type: boolean\n        value: true\n",
    )
    .expect("bounded loop Phase writes");
    let fixture = load_productive_execution_fixture(&workspace);
    let turn = |response_id: &str| ProviderTurn {
        token_usage: None,
        response_id: response_id.to_owned(),
        output_text: "{\"type\":\"boolean\",\"value\":false}".to_owned(),
        retained_items: Vec::new(),
        tool_calls: Vec::new(),
    };
    let mut provider = ScriptedProvider::new([turn("response-first"), turn("response-second")]);
    let mut attempts = MemoryAttempts::default();
    let mut sink = MemorySink::default();

    let execution = execute_productive_flow(
        fixture.execution(fixture.smoke_flow(), "productive-loop-exhaustion-fixture"),
        &mut provider,
        &mut attempts,
        &mut sink,
    )
    .expect("bounded loop failure becomes terminal events");

    assert!(execution.failed);
    assert_eq!(provider.bodies.len(), 2);
    assert_terminal_error_contains(&execution, "reached max_iterations");
    for event_type in [
        EventType::PhaseFailed,
        EventType::FlowFailed,
        EventType::SessionFailed,
    ] {
        assert_eq!(count_events(&sink.0, event_type), 1);
    }
}

#[test]
fn productive_failure_closes_every_open_runtime_scope_without_retrying() {
    let (_workspace, fixture) = disabled_smoke_productive_execution_fixture();
    let mut provider = ScriptedProvider::new([]);
    let mut attempts = MemoryAttempts::default();
    let mut sink = MemorySink::default();

    let execution = execute_productive_flow(
        ProductiveExecution {
            agent_instructions: "Agent guidance.",
            ..fixture.execution(fixture.smoke_flow(), "productive-failure-fixture")
        },
        &mut provider,
        &mut attempts,
        &mut sink,
    )
    .expect("runtime failure is represented by terminal events");

    assert!(execution.failed);
    assert_eq!(provider.bodies.len(), 1, "provider must not be retried");
    assert_eq!(attempts.intents.len(), 1);
    assert!(
        attempts.results.is_empty(),
        "failed dispatch remains uncertain"
    );
    for event_type in [
        EventType::PhaseFailed,
        EventType::FlowFailed,
        EventType::Error,
        EventType::SessionFailed,
    ] {
        assert_eq!(
            count_events(&sink.0, event_type),
            1,
            "each runtime scope has exactly one terminal failure"
        );
    }
    assert_eq!(sink.0.last().unwrap().event_type, EventType::SessionFailed);
    let durable_text = sink
        .0
        .iter()
        .map(|event| event.canonical_jsonl().expect("event JSON"))
        .collect::<String>();
    assert!(!durable_text.contains("scripted provider exhausted"));
    assert!(!durable_text.contains("secret-access"));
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

#[test]
fn a_productive_run_with_an_unsendable_credential_records_no_attempt() {
    let workspace = workspace_copy("smoke-flow");
    let fixture = load_productive_execution_fixture_with_credential(
        &workspace,
        "smoke-flow",
        CredentialRecord {
            credential_type: "oauth".to_owned(),
            access: "secret-access".to_owned(),
            refresh: "secret-refresh".to_owned(),
            expires: u64::MAX,
            account_id: "secret\naccount".to_owned(),
            is_fedramp: false,
        },
    );
    let mut provider = ScriptedProvider::new([string_provider_turn("response", "done")]);
    let mut attempts = MemoryAttempts::default();

    let result = execute_productive_flow(
        fixture.execution(fixture.smoke_flow(), "unsendable-credential"),
        &mut provider,
        &mut attempts,
        &mut MemorySink::default(),
    );

    assert!(result.is_err(), "{result:?}");
    assert!(attempts.intents.is_empty(), "{:?}", attempts.intents);
}
