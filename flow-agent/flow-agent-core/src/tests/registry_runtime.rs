mod own_script;

use super::{
    helpers::{empty_workspace, replace_registry_text, workspace_log_dir, workspace_session_dir},
    test_support::{copy_dir, fixture_dir, session_home_path, workspace_copy},
};
use crate::runtime::{
    session::run_flow,
    types::{EmitMode, RuntimeError},
};
use std::fs;

#[test]
fn registry_root_rejects_symlinked_path_components() {
    use std::os::unix::fs::symlink;

    let workspace = workspace_copy("smoke-flow");
    let outside = empty_workspace("outside-registry-root");
    copy_dir(
        &fixture_dir("smoke-flow").join("registry"),
        &outside.join("registry"),
    );
    symlink(&outside, session_home_path().join("link")).expect("registry root symlink created");
    fs::write(
        session_home_path().join("config.yaml"),
        "fixture_profile: stub-model\nregistry_root: link/registry\nstub_model: deterministic\n",
    )
    .expect("config rewrite succeeds");

    let err = run_flow(&workspace, "smoke-flow", EmitMode::Jsonl)
        .expect_err("symlinked registry root component must fail");

    assert!(matches!(
        err,
        RuntimeError::Registry(core_script::RegistryError::UnsafePath { message, .. })
            if message.contains("symlink")
    ));
    assert!(!workspace_session_dir(&workspace).exists());
}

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
