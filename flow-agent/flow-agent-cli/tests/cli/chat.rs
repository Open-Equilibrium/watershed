use super::{
    flow_command,
    process::{cli_child_watchdog, wait_with_input_and_output_before},
    test_support::{workspace_copy, workspace_session_dir},
};
use std::{
    path::Path,
    process::{Output, Stdio},
};

fn run_chat(workspace: &Path, input: &[u8]) -> Output {
    let child = flow_command()
        .current_dir(workspace)
        .arg("chat")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("flow binary should spawn");
    wait_with_input_and_output_before(child, input, cli_child_watchdog())
}

#[test]
fn chat_rejects_unusable_input_before_session_mutation() {
    let overlong = |chars: usize| [vec![b'x'; chars], vec![b'\n']].concat();
    let nonblank = "error: flow chat requires one nonblank stdin Flow reference\n";
    for (case, input, code, stderr) in [
        ("blank-only", b"\n   \n".to_vec(), 64, nonblank),
        ("slash-only", b"/\n".to_vec(), 64, nonblank),
        (
            "overlong",
            overlong(core_script::MAX_BLOCK_NAME_CHARS + 1),
            64,
            nonblank,
        ),
        ("overlong-1024", overlong(1_024), 64, nonblank),
        (
            "invalid-utf8",
            b"\xff\n".to_vec(),
            64,
            "error: flow chat stdin must be valid UTF-8\n",
        ),
        (
            "unknown-reference",
            b"/unknown\n".to_vec(),
            65,
            "error: registry root references missing flow unknown\n",
        ),
    ] {
        let workspace = workspace_copy("hello-flow");
        let output = run_chat(&workspace, &input);

        assert_eq!(output.status.code(), Some(code), "{case}");
        assert!(output.stdout.is_empty(), "{case}");
        assert_eq!(
            String::from_utf8(output.stderr).expect("stderr should be UTF-8"),
            stderr,
            "{case}"
        );
        assert!(!workspace_session_dir(&workspace).exists(), "{case}");
    }
}
