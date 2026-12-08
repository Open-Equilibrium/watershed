use super::super::{
    helpers::{disable_smoke_echo_tool, load_test_registry},
    support::write_registry_definition,
    test_support::workspace_copy,
};
use crate::runtime::{
    execution_plan::{FlowExecutionOptions, ToolSideEffectMode},
    planning::plan_flow,
    session::run_flow,
    types::{EmitMode, EventClock},
    validate::validate_session_log_text,
};
use proto::EventType;
use std::{fs, path::Path};

#[test]
fn planning_rejects_malformed_stub_results() {
    for (name, prompt, expected) in [
        (
            "invalid-list",
            "fixture-tool-request: none fixture-results: not-json",
            "fixture-results for say-smoke are invalid",
        ),
        (
            "empty-list",
            "fixture-tool-request: none fixture-results: []",
            "fixture-results for say-smoke must not be empty",
        ),
        (
            "invalid-single",
            "fixture-tool-request: none fixture-result: not-json",
            "fixture-result for say-smoke is invalid",
        ),
    ] {
        let workspace = workspace_copy("smoke-flow");
        write_registry_definition(
            &workspace,
            "instructions",
            "say-smoke",
            &format!("instruction:\n  id: say-smoke\n  name: SaySmoke\n  prompt: '{prompt}'\n"),
        );
        disable_smoke_echo_tool(&workspace);
        let registry = load_test_registry(&workspace, "smoke-flow");
        let flow = registry.flow_block("smoke-flow").expect("root Flow");
        let policy =
            core_policy::compile_policy_artifact(&registry, "smoke-flow").expect("policy compiles");
        let error = match plan_flow(
            &workspace,
            &registry,
            &policy,
            flow,
            name,
            FlowExecutionOptions::new(EventClock::fixed_fixture(), ToolSideEffectMode::Plan),
        ) {
            Ok(_) => panic!("malformed stub result must fail closed"),
            Err(error) => error,
        };
        assert!(error.to_string().contains(expected), "{error}");
    }
}

#[test]
fn composite_phase_exposes_tool_only_in_owning_leaf() {
    let workspace = workspace_copy("hello-flow");
    write_registry_definition(
        &workspace,
        "phases",
        "summarize",
        "phase:\n  id: summarize\n  name: Summarize\n  instruction_refs: []\n  tool_refs: []\n  phase_refs: [prepare-summary, write-summary-phase]\n  output:\n    type: string\n  result_from: write-summary-phase\n",
    );
    write_registry_definition(
        &workspace,
        "phases",
        "prepare-summary",
        "phase:\n  id: prepare-summary\n  name: PrepareSummary\n  instruction_refs: [write-output]\n  tool_refs: []\n  output:\n    type: string\n",
    );
    write_registry_definition(
        &workspace,
        "phases",
        "write-summary-phase",
        "phase:\n  id: write-summary-phase\n  name: WriteSummaryPhase\n  instruction_refs: [write-output]\n  tool_refs: [write-summary]\n  output:\n    type: string\n",
    );

    let output =
        run_flow(&workspace, "hello-flow", EmitMode::Jsonl).expect("composite Phase executes");

    assert!(!output.failed);
    let events = validate_session_log_text(
        Path::new("composite-phase.jsonl"),
        &output.session_id,
        &output.stdout,
    )
    .expect("composite Phase stream validates");
    let write_summary_starts = events
        .iter()
        .filter(|event| {
            event.event_type == EventType::ToolStarted
                && event
                    .payload
                    .get("tool_id")
                    .and_then(serde_json::Value::as_str)
                    == Some("write-summary")
        })
        .count();

    assert_eq!(write_summary_starts, 1);
    assert_eq!(
        fs::read_to_string(workspace.join("out/summary.txt")).expect("summary is written"),
        "hello\n"
    );
}
