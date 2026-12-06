use super::{flow_command, test_support::workspace_copy};

#[test]
fn registry_diagnostics_escape_terminal_controls() {
    let workspace = workspace_copy("smoke-flow");
    let hostile_flow_ref = "missing\u{1b}]0;owned\u{7}\n";

    let output = flow_command()
        .current_dir(&workspace)
        .args(["run", hostile_flow_ref])
        .output()
        .expect("flow binary should run");
    let stderr = String::from_utf8(output.stderr).expect("stderr should be UTF-8");

    assert_eq!(output.status.code(), Some(65));
    assert!(output.stdout.is_empty());
    assert!(!stderr.contains('\u{1b}'), "{stderr:?}");
    assert!(!stderr.contains('\u{7}'), "{stderr:?}");
    assert!(
        stderr.contains("missing\\u{1b}]0;owned\\u{7}\\n"),
        "{stderr:?}"
    );
    assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
}
