use super::super::{
    helpers::{
        add_bad_write_tool_to_summarize, assert_no_session_artifacts,
        workspace_with_later_invalid_own_script_path,
    },
    support::assert_denied,
    test_support::workspace_copy,
};
use crate::runtime::{
    session::run_flow,
    types::{EmitMode, RuntimeError},
};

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
fn run_flow_preflights_later_own_script_path_before_earlier_side_effects() {
    let workspace = workspace_with_later_invalid_own_script_path();

    let err = run_flow(&workspace, "hello-flow", EmitMode::Jsonl)
        .expect_err("later invalid own-script path must reject before earlier write");

    assert_denied(
        err,
        core_policy::DenyReasonCode::WriteDenied,
        "must be a file",
    );
    assert!(!workspace.join("out/partial.txt").exists());
    assert_no_session_artifacts(&workspace, "hello-flow");
}
