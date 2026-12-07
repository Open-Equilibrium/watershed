use super::{
    helpers::{empty_workspace, reserve_session_log},
    support::assert_active_session,
};
use crate::runtime::{
    fs_guards::{AnchoredDir, AnchoredWorkspace},
    session_authority::{SessionOwnershipLease, SessionOwnershipObserver},
    session_reservation::{acquire_anchored_session_lock, write_reserved_session_metadata},
    session_store::ensure_runtime_dirs,
};
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

#[test]
fn observer_opened_before_first_lease_tracks_later_ownership() {
    let workspace = empty_workspace("ownership-observer-before-first-lease");
    let session_id = "ownershipobserverfirst001";
    let observer = SessionOwnershipObserver::open(&workspace, session_id)
        .expect("observer opens before any lease exists");
    assert!(!observer.is_active().expect("absent authority reads"));

    let marker = workspace.join("first.lock");
    let lease = SessionOwnershipLease::acquire(&workspace, session_id, &marker)
        .expect("first lease acquires");
    assert!(
        observer.is_active().expect("held lease reads"),
        "an observer opened before the first lease must see it"
    );
    lease.release().expect("first lease releases");
    assert!(!observer.is_active().expect("released lease reads"));
}

const OWNERSHIP_CHILD_WORKSPACE: &str = "WATERSHED_TEST_OWNERSHIP_CHILD_WORKSPACE";
const OWNERSHIP_CHILD_SESSION_ID: &str = "WATERSHED_TEST_OWNERSHIP_CHILD_SESSION_ID";

fn run_session_ownership_child() -> bool {
    let Some(workspace) = std::env::var_os(OWNERSHIP_CHILD_WORKSPACE) else {
        return false;
    };
    let session_id =
        std::env::var(OWNERSHIP_CHILD_SESSION_ID).expect("child session id is configured");
    let workspace = PathBuf::from(workspace);
    let reservation =
        reserve_session_log(&workspace, &session_id).expect("child reserves session ownership");
    write_reserved_session_metadata(&reservation, None).expect("child activates session ownership");
    fs::write(workspace.join("ownership-child-ready"), b"ready")
        .expect("child readiness marker written");
    while !workspace.join("ownership-child-release").exists() {
        thread::sleep(Duration::from_millis(10));
    }
    true
}

fn runtime_sessions(workspace: &Path) -> (AnchoredWorkspace, AnchoredDir) {
    let sessions = ensure_runtime_dirs(workspace)
        .expect("runtime dirs")
        .sessions;
    let anchored = AnchoredWorkspace::open(workspace).expect("workspace opens");
    (anchored, sessions)
}

#[test]
fn host_local_owner_survives_deleted_workspace_marker_across_processes() {
    if run_session_ownership_child() {
        return;
    }
    let workspace = empty_workspace("cross-process-marker-deletion");
    let session_id = "crossprocess001";
    let mut child = spawn_session_ownership_child(&workspace, session_id);
    wait_for_ownership_child(&workspace, &mut child);
    let (anchored, sessions) = runtime_sessions(&workspace);
    fs::remove_file(sessions.path.join(format!("{session_id}.lock")))
        .expect("workspace marker removed directly");

    let second = acquire_anchored_session_lock(&anchored, &sessions, session_id);
    release_ownership_child(&workspace, &mut child);
    let Err(error) = second else {
        panic!("deleting the workspace marker must not grant a second process ownership");
    };
    assert_active_session(error, session_id, &format!("{session_id}.lock"));
}

struct OwnershipChild(std::process::Child);

impl Drop for OwnershipChild {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn spawn_session_ownership_child(workspace: &Path, session_id: &str) -> OwnershipChild {
    OwnershipChild(
        session_ownership_child_command(workspace, session_id)
            .spawn()
            .expect("ownership child starts"),
    )
}

fn session_ownership_child_command(workspace: &Path, session_id: &str) -> std::process::Command {
    let mut command =
        std::process::Command::new(std::env::current_exe().expect("current test executable"));
    let test_name = super::test_support::current_test_name();
    command
        .args(["--exact", &test_name, "--nocapture"])
        .env(OWNERSHIP_CHILD_WORKSPACE, workspace)
        .env(OWNERSHIP_CHILD_SESSION_ID, session_id);
    command
}

fn wait_for_ownership_child(workspace: &Path, child: &mut OwnershipChild) {
    let ready = workspace.join("ownership-child-ready");
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if ready.is_file() {
            return;
        }
        if let Some(status) = child.0.try_wait().expect("ownership child status reads") {
            panic!("ownership child exited before readiness: {status}");
        }
        thread::sleep(Duration::from_millis(10));
    }
    child
        .0
        .kill()
        .expect("timed-out ownership child terminates");
    child.0.wait().expect("timed-out ownership child reaped");
    panic!("ownership child did not become ready");
}

fn release_ownership_child(workspace: &Path, child: &mut OwnershipChild) {
    fs::write(workspace.join("ownership-child-release"), b"release")
        .expect("ownership child release marker written");
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Some(status) = child.0.try_wait().expect("ownership child status reads") {
            assert!(status.success(), "ownership child failed: {status}");
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    child
        .0
        .kill()
        .expect("timed-out ownership child terminates");
    child.0.wait().expect("timed-out ownership child reaped");
    panic!("ownership child did not exit after release");
}
