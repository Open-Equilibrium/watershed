mod own_script;

use super::{
    helpers::{replace_registry_text, workspace_log_dir, workspace_session_dir},
    test_support::workspace_copy,
};
use crate::runtime::{
    session::run_flow,
    types::{EmitMode, RuntimeError},
};

#[test]
fn run_flow_rejects_unknown_predefined_command_without_side_effects() {
    let workspace = workspace_copy("smoke-flow");
    replace_registry_text(
        &workspace,
        "tools/echo.yaml",
        "command_id: agent-echo",
        "command_id: agent-custom",
    );

    let err = run_flow(&workspace, "smoke-flow", EmitMode::Jsonl)
        .expect_err("unknown predefined command must fail closed");

    assert!(
        matches!(err, RuntimeError::Policy(message) if message.to_string().contains("unknown trusted command"))
    );
    assert!(
        !workspace_session_dir(&workspace)
            .join("smoke-flow.jsonl")
            .exists()
    );
    assert!(
        !workspace_log_dir(&workspace)
            .join("smoke-flow.log")
            .exists()
    );
}
