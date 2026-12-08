use super::helpers::empty_workspace;
use crate::runtime::{
    fs_guards::{AnchoredDir, AnchoredWorkspace},
    session_authority::session_ownership_is_active,
    session_reservation::acquire_anchored_session_lock,
    session_store::ensure_runtime_dirs,
    types::RuntimeError,
};
use std::path::Path;

fn runtime_sessions(workspace: &Path) -> (AnchoredWorkspace, AnchoredDir) {
    let sessions = ensure_runtime_dirs(workspace)
        .expect("runtime dirs")
        .sessions;
    let anchored = AnchoredWorkspace::open(workspace).expect("workspace opens");
    (anchored, sessions)
}

#[test]
fn session_lock_rejects_a_directory_from_another_workspace() {
    let authority_workspace = empty_workspace("bound-session-lock-a");
    let marker_workspace = empty_workspace("bound-session-lock-b");
    let (authority, authority_sessions) = runtime_sessions(&authority_workspace);
    let (_, marker_sessions) = runtime_sessions(&marker_workspace);

    let Err(error) =
        acquire_anchored_session_lock(&authority, &marker_sessions, "boundsessionlock001")
    else {
        panic!("workspace A authority cannot publish a workspace B marker");
    };

    assert!(matches!(error, RuntimeError::Protocol(_)), "{error}");
    assert!(
        !authority_sessions
            .path
            .join("boundsessionlock001.lock")
            .exists()
    );
    assert!(
        !marker_sessions
            .path
            .join("boundsessionlock001.lock")
            .exists()
    );
    assert!(
        !session_ownership_is_active(&authority_workspace, "boundsessionlock001")
            .expect("workspace A authority reads")
    );
}
