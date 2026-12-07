use super::{flow_command, test_support::workspace_copy};

#[test]
fn invalid_command_arguments_print_usage_errors() {
    let workspace = workspace_copy("smoke-flow");
    for (args, expected) in [
        (vec!["run", "--emit"], "unknown argument"),
        (
            vec!["run", "smoke-flow", "--emit", "human"],
            "unsupported emit mode",
        ),
        (
            vec!["run", "smoke-flow", "--emit"],
            "missing value for --emit",
        ),
        (vec!["run", "smoke-flow", "--bogus"], "unknown argument"),
        (vec!["sessions", "--bogus"], "usage: flow sessions"),
        (vec!["replay"], "usage: flow replay"),
        (
            vec!["tail", "smoke001", "smoke001", "--emit", "human"],
            "unsupported emit mode",
        ),
        (
            vec!["tail", "smoke001", "smoke001", "--emit"],
            "missing value for --emit",
        ),
        (
            vec!["tail", "smoke001", "smoke001", "--timeout-ms"],
            "missing value for --timeout-ms",
        ),
        (
            vec!["tail", "smoke001", "smoke001", "--timeout-ms", "slow"],
            "invalid --timeout-ms value",
        ),
        (
            vec!["tail", "smoke001", "smoke001", "--bogus"],
            "unknown argument",
        ),
    ] {
        let output = flow_command()
            .current_dir(&workspace)
            .args(&args)
            .output()
            .expect("flow binary should run");

        assert_eq!(output.status.code(), Some(64), "{args:?}");
        let stderr = String::from_utf8(output.stderr).expect("stderr should be UTF-8");
        assert!(stderr.contains(expected), "{stderr}");
        assert!(output.stdout.is_empty(), "{args:?}");
    }
}
