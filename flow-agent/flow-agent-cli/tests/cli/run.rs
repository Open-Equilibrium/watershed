use super::{
    flow_command,
    process::closed_pipe_stdout,
    test_support::{
        TempWorkspace, expected_stream, workspace_copy, workspace_log_dir, workspace_session_dir,
    },
};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Output, Stdio},
};

fn run_with_stdin(workspace: &Path, input: &[u8]) -> Output {
    let mut child = flow_command()
        .current_dir(workspace)
        .args(["run", "smoke-flow", "--inputs", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("stdin-input run starts");
    child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(input)
        .expect("stdin input is written");
    child.wait_with_output().expect("stdin-input run finishes")
}

fn assert_golden_streams(fixture: &str, flow: &str, code: i32) -> TempWorkspace {
    let workspace = workspace_copy(fixture);
    let expected = expected_stream(fixture, &format!("{flow}.jsonl"));
    for args in [
        vec!["run", flow],
        vec!["replay", flow, flow],
        vec!["tail", flow, flow],
    ] {
        let output = flow_command()
            .current_dir(&workspace)
            .args(&args)
            .args(["--emit", "jsonl"])
            .output()
            .expect("flow binary should run");

        assert_eq!(output.status.code(), Some(code), "{args:?}");
        assert!(output.stderr.is_empty(), "{args:?}");
        assert_eq!(
            String::from_utf8(output.stdout).expect("stdout should be UTF-8"),
            expected,
            "{args:?}"
        );
    }
    workspace
}

#[test]
fn a_failed_run_has_no_side_effects_and_replays_and_tails_the_same_stream() {
    let workspace = assert_golden_streams("negative", "negative-write", 65);

    assert!(!workspace.join("out/forbidden.txt").exists());
}

#[test]
fn a_run_persists_its_golden_stream_outside_the_productive_inventory() {
    let workspace = assert_golden_streams("smoke-flow", "smoke-flow", 0);

    assert_eq!(
        fs::read_to_string(workspace_session_dir(&workspace).join("smoke-flow.jsonl"))
            .expect("session log is written"),
        expected_stream("smoke-flow", "smoke-flow.jsonl")
    );
    assert!(
        workspace_log_dir(&workspace)
            .join("smoke-flow.log")
            .is_file(),
        "structured run log should be written"
    );
    let sessions = flow_command()
        .current_dir(&workspace)
        .args(["sessions", "status"])
        .output()
        .expect("flow binary should run");
    assert!(sessions.status.success());
    let sessions_stdout = String::from_utf8(sessions.stdout).expect("stdout should be UTF-8");
    assert!(sessions_stdout.is_empty(), "{sessions_stdout}");
    let json_status = flow_command()
        .current_dir(&workspace)
        .args(["sessions", "status", "--emit", "jsonl"])
        .output()
        .expect("JSON status should run");
    assert!(json_status.status.success());
    assert!(json_status.stderr.is_empty());
    let page: serde_json::Value =
        serde_json::from_slice(&json_status.stdout).expect("JSON status should be valid");
    assert_eq!(page["schema"], "flow-conversation-status-page-v0");
    assert_eq!(page["conversations"], serde_json::json!([]));
}

#[test]
fn run_accepts_one_typed_root_input_file_or_stdin() {
    let file_workspace = workspace_copy("smoke-flow");
    fs::write(
        file_workspace.join("input.json"),
        r#"{"schema":"flow-run-input-v0","value":{"type":"string","value":"from-file"}}"#,
    )
    .expect("input fixture written");
    let from_file = flow_command()
        .current_dir(&file_workspace)
        .args([
            "run",
            "smoke-flow",
            "--inputs",
            "input.json",
            "--emit",
            "jsonl",
        ])
        .output()
        .expect("file-input run starts");
    assert!(
        from_file.status.success(),
        "{}",
        String::from_utf8_lossy(&from_file.stderr)
    );

    let from_stdin = run_with_stdin(
        &workspace_copy("smoke-flow"),
        br#"{"schema":"flow-run-input-v0","value":{"type":"string","value":"from-stdin"}}"#,
    );
    assert!(
        from_stdin.status.success(),
        "{}",
        String::from_utf8_lossy(&from_stdin.stderr)
    );

    let invalid_workspace = workspace_copy("smoke-flow");
    let invalid = flow_command()
        .current_dir(&invalid_workspace)
        .args(["run", "smoke-flow", "--inputs", "missing.json"])
        .output()
        .expect("invalid input run starts");
    assert!(!invalid.status.success());
}

#[test]
fn run_rejects_stdin_input_above_the_byte_limit() {
    let mut input =
        br#"{"schema":"flow-run-input-v0","value":{"type":"string","value":"stdin"}}"#.to_vec();
    input.resize(flow_agent_core::MAX_FLOW_RUN_INPUT_BYTES + 1, b' ');

    let output = run_with_stdin(&workspace_copy("smoke-flow"), &input);

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("run input stdin exceeds"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn productive_run_reports_provider_failure_directly() {
    let workspace = workspace_copy("hello-flow");
    fs::write(
        super::test_support::session_home_path().join("config.yaml"),
        "model: gpt-fixture\nmodel_context_limit: 128000\noutput_reserve: 16384\nprovider: openai-codex\nregistry_root: registry\n",
    )
    .expect("productive config written");
    let isolated_config = workspace.join("isolated-user-config");
    fs::create_dir(&isolated_config).expect("isolated config directory created");

    let output = flow_command()
        .current_dir(&workspace)
        .env("XDG_CONFIG_HOME", &isolated_config)
        .args(["run", "hello-flow"])
        .output()
        .expect("productive run should start");
    let stderr = String::from_utf8(output.stderr).expect("stderr should be UTF-8");

    assert!(!output.status.success());
    assert!(stderr.starts_with("error: "), "{stderr}");
    assert!(!workspace_session_dir(&workspace).exists());
}

#[test]
fn closed_stdout_pipe_does_not_panic_for_jsonl_run() {
    let workspace = workspace_copy("smoke-flow");
    let output = flow_command()
        .current_dir(&workspace)
        .args(["run", "smoke-flow", "--emit", "jsonl"])
        .stdout(closed_pipe_stdout())
        .stderr(Stdio::piped())
        .output()
        .expect("flow binary should run");
    let stderr = String::from_utf8(output.stderr).expect("stderr should be UTF-8");

    assert!(output.status.success(), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
}
