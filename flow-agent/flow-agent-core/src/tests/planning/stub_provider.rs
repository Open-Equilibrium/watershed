use super::super::{
    helpers::replace_registry_text, support::write_registry_definition,
    test_support::workspace_copy,
};
use crate::runtime::{session::run_flow, types::EmitMode, validate::validate_session_log_text};
use proto::EventType;
use std::{collections::BTreeSet, fs, path::Path};

#[test]
fn repeated_phase_loop_gets_unique_executions() {
    let workspace = workspace_copy("smoke-flow");
    replace_registry_text(
        &workspace,
        "instructions/say-smoke.yaml",
        "prompt: \"Emit the deterministic smoke response from the stub model.\"",
        "prompt: 'fixture-tool-request: none fixture-results: [{\"type\":\"string\",\"value\":\"again\"},{\"type\":\"string\",\"value\":\"done\"}]'",
    );
    replace_registry_text(
        &workspace,
        "phases/smoke.yaml",
        "  output:\n    type: string",
        "  output:\n    type: string\n  loop:\n    max_iterations: 2\n    until:\n      path: []\n      equals:\n        type: string\n        value: done",
    );

    let output = run_flow(&workspace, "smoke-flow", EmitMode::Jsonl)
        .expect("the Phase loop executes more than once");
    let events =
        validate_session_log_text(&output.session_path, &output.session_id, &output.stdout)
            .expect("repeated Phase stream validates");
    let executions = events
        .iter()
        .filter(|event| {
            event.event_type == EventType::PhaseEntered && event.payload["phase_id"] == "smoke"
        })
        .map(|event| {
            event.payload["phase_execution_id"]
                .as_str()
                .expect("execution id")
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(executions.len(), 2);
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
