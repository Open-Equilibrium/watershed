use super::{
    flow_command,
    process::wait_with_output_before,
    test_support::{expected_stream, workspace_copy, workspace_session_dir},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

fn write_non_terminal_session_prefix(fixture: &Path) -> (PathBuf, String) {
    flow_agent_core::conversation_status(fixture, None, flow_agent_core::EmitMode::Jsonl)
        .expect("session store initializes");
    let session_dir = workspace_session_dir(fixture);
    fs::create_dir_all(&session_dir).expect("session dir created");
    let prefix = expected_stream("smoke-flow", "smoke-flow.jsonl")
        .lines()
        .next()
        .expect("golden has session.started")
        .to_owned()
        + "\n";
    let session_path = session_dir.join("smoke-flow.jsonl");
    fs::write(&session_path, &prefix).expect("partial session written");
    (session_path, prefix)
}

#[test]
fn tail_stops_at_the_current_prefix_without_following() {
    if super::test_support::run_current_test_isolated_session_home() {
        return;
    }

    for flags in [&["--timeout-ms", "25"][..], &["--no-follow"][..]] {
        let fixture = workspace_copy("smoke-flow");
        let (session_path, prefix) = write_non_terminal_session_prefix(&fixture);

        let child = flow_command()
            .current_dir(&fixture)
            .args(["tail", "smoke-flow", "smoke-flow", "--emit", "jsonl"])
            .args(flags)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("flow binary should spawn");
        let output = wait_with_output_before(child, Duration::from_secs(2));

        assert!(output.status.success(), "{flags:?}");
        assert!(output.stderr.is_empty(), "{flags:?}");
        assert_eq!(
            String::from_utf8(output.stdout).expect("stdout should be UTF-8"),
            prefix,
            "{flags:?}"
        );
        assert_eq!(
            fs::read_to_string(session_path).expect("partial session remains readable"),
            prefix,
            "{flags:?}"
        );
    }
}
