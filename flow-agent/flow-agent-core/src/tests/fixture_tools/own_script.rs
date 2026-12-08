use crate::runtime::{
    fixture_tools::{compile_own_script_operations, evaluate_script_command},
    types::RuntimeError,
};

#[test]
fn own_script_echo_rejects_compound_commands() {
    for body in [
        "echo ready; cat ../outside.txt > out/result.txt",
        "echo ready | cat > out/result.txt",
        "echo ready && cat > out/result.txt",
    ] {
        let error = compile_own_script_operations(body)
            .expect_err("unquoted shell operators are not literal echo text");
        assert!(
            matches!(error, RuntimeError::Protocol(_)),
            "{body}: {error}"
        );
    }
    let write = compile_own_script_operations("echo 'a; b' > out/r.txt")
        .expect("quoted operators stay literal")
        .expect("redirection plans a write");
    assert_eq!(write.contents, b"a; b\n");
}

#[test]
fn own_script_redirection_target_is_one_literal_path() {
    for body in [
        "echo ready > out/result.txt;cat",
        "echo ready > out/result.txt&cat",
        "echo ready > out/`id`.txt",
        "echo ready > 'out/a';'b'",
    ] {
        assert!(
            compile_own_script_operations(body).is_err(),
            "{body}: an unquoted or nested target is not one literal path"
        );
    }
    let write = compile_own_script_operations("echo ready > \"out/quoted;name.txt\"")
        .expect("quoted operators in a target stay literal")
        .expect("redirection plans a write");
    assert_eq!(write.target, "out/quoted;name.txt");
}

#[test]
fn printf_uses_bounded_posix_string_conversions() {
    for (command, expected) in [
        ("printf '%s:%s\\n' \"$SUMMARY\"", b"hello:\n".as_slice()),
        ("printf '%%:%s\\n' $SUMMARY", b"%:hello\n".as_slice()),
        ("printf '[%s]\\n'", b"[]\n".as_slice()),
    ] {
        assert_eq!(
            evaluate_script_command(command).expect("supported printf evaluates"),
            expected,
            "{command}"
        );
    }
    for command in [
        "printf '%d' $SUMMARY",
        "printf '%'",
        "printf '%1$s' $SUMMARY",
    ] {
        assert!(
            matches!(
                evaluate_script_command(command),
                Err(RuntimeError::Protocol(message))
                    if message.contains("unsupported own-script printf conversion")
            ),
            "{command}"
        );
    }
}
