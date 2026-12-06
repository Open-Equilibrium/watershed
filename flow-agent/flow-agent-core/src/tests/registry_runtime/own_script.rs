use super::super::{
    helpers::{
        add_bad_write_tool_to_summarize, assert_no_session_artifacts, replace_registry_text,
        workspace_log_dir, workspace_session_dir,
    },
    support::assert_denied,
    test_support::{session_home_path, workspace_copy},
};
use crate::runtime::{
    session::run_flow,
    types::{EmitMode, RuntimeError},
};
use std::fs;

#[test]
fn run_flow_preflights_later_invalid_tool_before_earlier_side_effects() {
    let workspace = workspace_copy("hello-flow");
    add_bad_write_tool_to_summarize(&workspace, "cat ../outside.txt");

    let err = run_flow(&workspace, "hello-flow", EmitMode::Jsonl)
        .expect_err("later invalid tool must reject before earlier write");

    assert!(
        matches!(err, RuntimeError::Protocol(message) if message.contains("unsupported own-script command"))
    );
    assert!(!workspace.join("out/summary.txt").exists());
    assert_no_session_artifacts(&workspace, "hello-flow");
}

#[test]
fn run_flow_preflights_outputs_even_when_later_phase_has_sandbox_denial() {
    let workspace = workspace_copy("hello-flow");
    replace_registry_text(
        &workspace,
        "flows/hello-flow.yaml",
        "phase_refs: [inspect, summarize]",
        "phase_refs: [inspect, summarize, negative-no-tools]",
    );
    fs::write(
        session_home_path()
            .join("registry/instructions/deny-attempt.yaml"),
        "instruction:\n  id: deny-attempt\n  name: DenyAttempt\n  prompt: Attempt the negative action selected by the fixture.\n",
    )
    .expect("negative instruction written");
    fs::write(
        session_home_path().join("registry/tools/negative-tool.yaml"),
        "tool:\n  id: negative-tool\n  name: NegativeTool\n  tool_kind: predefined-command\n  command:\n    command_id: agent-negative\n    argv: [\"write\"]\n  allowed_parameters: []\n",
    )
    .expect("negative sentinel tool written");
    fs::write(
        session_home_path()
            .join("registry/phases/negative-no-tools.yaml"),
        "phase:\n  id: negative-no-tools\n  name: NegativeNoTools\n  instruction_refs: [deny-attempt]\n  tool_refs: [negative-tool]\n  output:\n    type: string\n",
    )
    .expect("negative phase written");
    fs::create_dir_all(workspace.join("out/summary.txt")).expect("conflicting output directory");

    let err = run_flow(&workspace, "hello-flow", EmitMode::Jsonl)
        .expect_err("invalid output path must preflight before runtime setup");

    assert_denied(
        err,
        core_policy::DenyReasonCode::WriteDenied,
        "must be a file",
    );
    assert!(!workspace_session_dir(&workspace).exists());
    assert!(!workspace_log_dir(&workspace).exists());
}
