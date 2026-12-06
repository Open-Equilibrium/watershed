use super::{helpers::empty_workspace, support::assert_active_session};
use crate::runtime::{
    fs_guards::{AnchoredDir, AnchoredWorkspace},
    session_authority::session_ownership_is_active,
    session_reservation::acquire_anchored_session_lock,
    session_store::ensure_runtime_dirs,
};
use std::{fs, path::Path};

fn runtime_sessions(workspace: &Path) -> (AnchoredWorkspace, AnchoredDir) {
    let sessions = ensure_runtime_dirs(workspace)
        .expect("runtime dirs")
        .sessions;
    let anchored = AnchoredWorkspace::open(workspace).expect("workspace opens");
    (anchored, sessions)
}

#[test]
fn earlier_lock_guard_cannot_release_a_later_owner_at_the_same_path() {
    let workspace = empty_workspace("sequential-lock-owners");
    let (anchored, sessions) = runtime_sessions(&workspace);
    let first = acquire_anchored_session_lock(&anchored, &sessions, "sequential001")
        .expect("first owner acquires");
    first.path.remove().expect("first lock unlinked externally");
    let Err(second) = acquire_anchored_session_lock(&anchored, &sessions, "sequential001") else {
        panic!("workspace marker deletion cannot grant ownership");
    };
    assert_active_session(second, "sequential001", "sequential001.lock");

    first
        .release()
        .expect_err("marker deletion remains visible when authority releases");
    let second = acquire_anchored_session_lock(&anchored, &sessions, "sequential001")
        .expect("second owner acquires");
    assert!(second.path.diagnostic_path().is_file());
    assert!(
        session_ownership_is_active(&workspace, "sequential001")
            .expect("second owner's authority reads")
    );
    drop(first);
    assert!(
        session_ownership_is_active(&workspace, "sequential001")
            .expect("second owner's authority survives earlier guard drop")
    );
    second
        .release()
        .expect("second owner releases its own lock");
    assert!(second.path.diagnostic_path().exists());
}

#[test]
fn lock_release_rejects_hardlinked_ownership_without_removing_either_name() {
    let workspace = empty_workspace("hardlinked-lock-owner");
    let (anchored, sessions) = runtime_sessions(&workspace);
    let guard = acquire_anchored_session_lock(&anchored, &sessions, "hardlock001")
        .expect("lock owner acquires");
    let alias = workspace.join("lock-alias");
    fs::hard_link(guard.path.diagnostic_path(), &alias).expect("lock hard link created");

    let err = guard
        .release()
        .expect_err("hard-linked ownership must fail closed");

    assert!(err.to_string().contains("hard-linked"), "{err}");
    assert!(guard.path.diagnostic_path().is_file());
    assert!(alias.is_file());
    fs::remove_file(&alias).expect("hard-link alias removed");
    guard.release().expect("owner releases after alias removal");
}

#[test]
fn lock_release_rejects_symlink_replacement_without_touching_its_target() {
    use std::os::unix::fs::symlink;

    let workspace = empty_workspace("symlink-lock-owner");
    let (anchored, sessions) = runtime_sessions(&workspace);
    let guard = acquire_anchored_session_lock(&anchored, &sessions, "symlinklock001")
        .expect("lock owner acquires");
    let target = workspace.join("foreign-lock-target");
    fs::write(&target, b"foreign").expect("foreign target written");
    guard.path.remove().expect("owned lock unlinked externally");
    symlink(&target, guard.path.diagnostic_path()).expect("foreign symlink installed");

    let err = guard
        .release()
        .expect_err("symlink replacement must fail closed");

    assert!(
        err.to_string()
            .contains("must not be a symlink or reparse point")
            || err.to_string().contains("unlinked while open"),
        "{err}"
    );
    assert_eq!(
        fs::read(&target).expect("foreign target remains readable"),
        b"foreign"
    );
    assert!(
        fs::symlink_metadata(guard.path.diagnostic_path())
            .expect("foreign symlink remains")
            .file_type()
            .is_symlink()
    );
    fs::remove_file(guard.path.diagnostic_path()).expect("foreign symlink removed");
}
