use super::{flow_command, test_support::empty_workspace_under};
use std::{path::Path, process::Output};

fn run_executor(config_root: &Path, args: &[&str]) -> Output {
    flow_command()
        .env("HOME", config_root.as_os_str())
        .env("XDG_CONFIG_HOME", config_root.as_os_str())
        .args(args)
        .output()
        .expect("flow command runs")
}

#[test]
fn executor_commands_have_closed_grammar() {
    let config_root = empty_workspace_under(Path::new(env!("CARGO_TARGET_TMPDIR")));
    for (args, expected) in [
        (vec!["executor"], "usage: flow executor"),
        (
            vec!["executor", "configure"],
            "usage: flow executor configure",
        ),
        (
            vec!["executor", "configure", "--path", "relative"],
            "absolute",
        ),
        (
            vec!["executor", "configure", "--default", "--path", "x"],
            "usage: flow executor configure",
        ),
        (vec!["executor", "unknown"], "usage: flow executor"),
    ] {
        let output = run_executor(&config_root, &args);

        assert_eq!(output.status.code(), Some(64), "{output:?}");
        let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is UTF-8");
        assert!(stderr.contains(expected), "{expected}: {output:?}");
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn executor_default_reports_when_no_custom_override_existed() {
    let config_root = empty_workspace_under(Path::new(env!("CARGO_TARGET_TMPDIR")));
    let output = run_executor(&config_root, &["executor", "configure", "--default"]);

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        std::str::from_utf8(&output.stdout).expect("stdout is UTF-8"),
        "Default sibling resolution already active\n"
    );
    assert!(output.stderr.is_empty(), "{output:?}");
}
