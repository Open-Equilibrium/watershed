use super::super::helpers::empty_workspace;
use crate::runtime::{
    fs_guards::{AnchoredFile, open_anchored_session_log_append_file},
    session_store::ensure_runtime_dirs,
    types::RuntimeError,
};

use crate::runtime::fs_guards::validate_real_file;
use std::{fs, path::Path};

fn session_file(workspace: &Path, name: &str) -> AnchoredFile {
    ensure_runtime_dirs(workspace)
        .expect("runtime dirs")
        .sessions
        .file(name)
}

#[test]
fn real_file_validation_rejects_a_directory() {
    let workspace = empty_workspace("real-file-directory");
    let metadata = fs::metadata(&*workspace).expect("directory metadata reads");

    let error = validate_real_file(&workspace, &metadata)
        .expect_err("a directory must not pass file validation");

    assert!(matches!(error, RuntimeError::Protocol(message) if message.contains("must be a file")));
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
