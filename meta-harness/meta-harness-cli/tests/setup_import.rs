#![allow(clippy::unwrap_used)]

use std::process::Command;

#[test]
fn setup_import_requires_a_person_and_a_terminal_before_connecting() {
    let mut command = Command::new(env!("CARGO_BIN_EXE_meta"));
    let home = std::env::temp_dir().join(format!("missing-import-home-{}", std::process::id()));
    command
        .env_clear()
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("META_HARNESS_HOME", &home)
        .args(["config", "import"]);
    for reason in ["interactive terminal", "person"] {
        let output = command.output().unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains(reason));
        command.env(meta_harness_core::T3_THREAD, "fixture");
    }
    assert!(command.arg("--help").output().unwrap().status.success());
    assert!(!home.exists());
}
