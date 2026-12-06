use super::{
    flow_command,
    process::wait_with_output_before,
    test_support::{workspace_copy, workspace_session_dir},
};
use std::{
    process::{Command, Stdio},
    time::Duration,
};

#[test]
fn sigint_while_waiting_for_chat_or_run_input_exits_with_130_without_a_run() {
    for (fixture, args) in [
        ("hello-flow", &["chat"][..]),
        ("smoke-flow", &["run", "smoke-flow", "--inputs", "-"][..]),
    ] {
        let workspace = workspace_copy(fixture);
        let mut child = flow_command()
            .current_dir(&workspace)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("waiting process starts");
        std::thread::sleep(Duration::from_millis(100));
        assert!(
            child
                .try_wait()
                .expect("waiting child status is readable")
                .is_none(),
            "{args:?} must still be waiting for its input"
        );
        let signal = Command::new("kill")
            .args(["-s", "INT", &child.id().to_string()])
            .output()
            .expect("SIGINT sender starts");
        assert!(
            signal.status.success(),
            "{}",
            String::from_utf8_lossy(&signal.stderr)
        );
        let output = wait_with_output_before(child, Duration::from_secs(2));

        assert_eq!(output.status.code(), Some(130), "{args:?}");
        assert!(
            !workspace_session_dir(&workspace).exists(),
            "{args:?}: an incomplete request must not create a Run"
        );
    }
}
