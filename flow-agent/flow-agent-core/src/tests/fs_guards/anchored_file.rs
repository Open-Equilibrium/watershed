use super::super::helpers::empty_workspace;
use crate::runtime::{
    fs_guards::{AnchoredFile, open_anchored_session_log_append_file},
    session_store::ensure_runtime_dirs,
    types::RuntimeError,
};

use std::{fs, path::Path};

fn session_file(workspace: &Path, name: &str) -> AnchoredFile {
    ensure_runtime_dirs(workspace)
        .expect("runtime dirs")
        .sessions
        .file(name)
}

#[test]
fn append_rejects_hardlinked_leaf_without_changing_target() {
    let workspace = empty_workspace("session-hardlink");
    let outside = empty_workspace("outside-session-hardlink");
    let session_path = session_file(&workspace, "race001.jsonl");
    let outside_target = outside.join("victim.jsonl");
    fs::write(&outside_target, "outside\n").expect("outside target written");
    fs::hard_link(&outside_target, session_path.diagnostic_path()).expect("session hard link");

    let err = open_anchored_session_log_append_file(&session_path)
        .expect_err("hard-linked session leaf must reject before append");
    assert!(matches!(err, RuntimeError::Protocol(message) if message.contains("hard-linked")));
    assert_eq!(
        fs::read_to_string(&outside_target).expect("outside target readable"),
        "outside\n"
    );
}

#[test]
fn session_log_append_rejects_a_fifo_without_blocking() {
    let workspace = empty_workspace("session-append-fifo");
    let session_path = session_file(&workspace, "fifo001.jsonl");
    let status = std::process::Command::new("mkfifo")
        .arg(session_path.diagnostic_path())
        .status()
        .expect("mkfifo runs");
    assert!(status.success(), "mkfifo creates the test FIFO");

    let (result_tx, result_rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = result_tx.send(open_anchored_session_log_append_file(&session_path).map(drop));
    });
    let result = result_rx
        .recv_timeout(std::time::Duration::from_secs(1))
        .expect("a FIFO is refused without waiting for a writer");
    result.expect_err("a FIFO is not a session log");
}
