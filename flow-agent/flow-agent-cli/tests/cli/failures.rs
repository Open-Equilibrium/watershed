use super::{flow_command, test_support::workspace_copy};

#[test]
fn failed_human_commands_report_the_terminal_reason() {
    let workspace = workspace_copy("negative");
    let output = flow_command()
        .current_dir(&workspace)
        .args(["run", "negative-write"])
        .output()
        .expect("flow binary should run");

    assert_eq!(output.status.code(), Some(65));
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be UTF-8");
    assert_eq!(
        stdout,
        "flow negative-write (session negative-write) failed (write_denied): write outside declared roots denied\n"
    );
    assert!(!stdout.contains("completed"));
    assert!(
        !workspace.join("out/forbidden.txt").exists(),
        "failed human run must not create side effects after rejection"
    );

    for (command, expected) in [
        (
            "replay",
            "run negative-write replayed: failed (write_denied): write outside declared roots denied\n",
        ),
        (
            "tail",
            "run negative-write tailed: failed (write_denied): write outside declared roots denied\n",
        ),
    ] {
        let output = flow_command()
            .current_dir(&workspace)
            .args([command, "negative-write", "negative-write"])
            .output()
            .expect("flow binary should run");

        assert_eq!(output.status.code(), Some(65), "{command}");
        assert!(output.stderr.is_empty(), "{command}");
        assert_eq!(
            String::from_utf8(output.stdout).expect("stdout should be UTF-8"),
            expected,
            "{command}"
        );
    }
}
