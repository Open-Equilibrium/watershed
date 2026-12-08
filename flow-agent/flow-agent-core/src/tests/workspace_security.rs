mod root_binding;

use super::{
    helpers::{assert_no_session_artifacts, empty_workspace},
    support::assert_denied,
    test_support::workspace_copy,
};
use crate::runtime::{
    fs_guards::replacement_temp_path,
    session::run_flow,
    types::{EmitMode, RuntimeError, terminal_failure_reason},
    validate::validate_session_log_text,
};
use proto::EventType;
use std::{fs, path::Path};

#[test]
fn run_flow_rejects_symlinked_session_leaf_without_side_effects() {
    use std::os::unix::fs::symlink;

    let workspace = workspace_copy("smoke-flow");
    let outside = empty_workspace("outside-session");
    let session_dir = crate::tests::helpers::ensure_workspace_session_dir(&workspace);
    let outside_target = outside.join("victim.jsonl");
    symlink(&outside_target, session_dir.join("smoke-flow.jsonl")).expect("session leaf symlink");

    let err = run_flow(&workspace, "smoke-flow", EmitMode::Jsonl)
        .expect_err("symlinked session leaf must fail");

    assert!(matches!(err, RuntimeError::Protocol(message) if message.contains("symlink")));
    assert!(!outside_target.exists());
    assert_no_session_artifacts(&workspace, "smoke-flow");
}

#[test]
fn run_flow_rejects_linked_summary_leaf_without_side_effects() {
    use std::os::unix::fs::symlink;

    type LinkFn = fn(&Path, &Path) -> std::io::Result<()>;
    let cases: [(&str, LinkFn, core_policy::DenyReasonCode, &str); 2] = [
        (
            "symlink",
            |target, link| symlink(target, link),
            core_policy::DenyReasonCode::SymlinkEscapeDenied,
            "symlink",
        ),
        (
            "hard link",
            |target, link| fs::hard_link(target, link),
            core_policy::DenyReasonCode::WriteDenied,
            "hard-linked",
        ),
    ];
    for (label, link, reason, fragment) in cases {
        let workspace = workspace_copy("hello-flow");
        let outside = empty_workspace(&format!("outside-summary-{}", label.replace(' ', "-")));
        let outside_target = outside.join("summary.txt");
        fs::write(&outside_target, "outside\n").expect("outside target written");
        fs::create_dir_all(workspace.join("out")).expect("out dir");
        link(&outside_target, &workspace.join("out/summary.txt")).expect("summary leaf links");

        let err = run_flow(&workspace, "hello-flow", EmitMode::Jsonl)
            .expect_err("linked summary leaf must fail");

        assert_denied(err, reason, fragment);
        assert_eq!(
            fs::read_to_string(&outside_target).expect("outside target readable"),
            "outside\n",
            "{label}"
        );
        assert_no_session_artifacts(&workspace, "hello-flow");
    }
}

#[test]
fn run_flow_commits_failure_stream_when_apply_side_effects_fail() {
    let workspace = workspace_copy("hello-flow");
    let summary_path = workspace.join("out/summary.txt");
    for attempt in 0..100 {
        let temp_path =
            replacement_temp_path(&summary_path, attempt).expect("replacement temp path is valid");
        fs::write(temp_path, b"collision").expect("replacement temp collision written");
    }

    let output = run_flow(&workspace, "hello-flow", EmitMode::Jsonl)
        .expect("apply-time side effect failure is recorded as a failed run");

    assert!(output.failed);
    assert!(
        output.stdout.contains("\"reason\":\"write_denied\""),
        "{}",
        output.stdout
    );
    assert!(!summary_path.exists());
    let events = validate_session_log_text(
        Path::new("apply-denial-temp-collision.jsonl"),
        &output.session_id,
        &output.stdout,
    )
    .expect("failed apply stream validates");
    assert!(
        events
            .iter()
            .any(|event| event.event_type == EventType::ToolFailed)
    );
    assert_eq!(terminal_failure_reason(&events), Some("write_denied"));
    assert_eq!(
        fs::read_to_string(&output.session_path).expect("session log readable"),
        output.stdout
    );
    assert!(
        crate::tests::helpers::workspace_log_dir(&workspace)
            .join("hello-flow.log")
            .exists()
    );
}
