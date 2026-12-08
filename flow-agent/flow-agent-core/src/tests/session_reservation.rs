use super::helpers::{
    empty_workspace, reserve_session_log, reserve_session_log_with_publish_observer,
};
use crate::runtime::{
    fs_guards::{AnchoredWorkspace, set_owned_file_remove_observer},
    session_authority::{SessionOwnershipLease, session_ownership_is_active},
    session_definition::SessionDefinitionMetadata,
    session_lock::{SessionReservation, open_or_create_anchored_session_marker},
    session_reservation::{
        materialize_session_candidate, reserve_unique_session_candidate_with_anchored_workspace,
        session_log_metadata_text, set_candidate_pre_lease_observer_for_test,
        set_metadata_pre_activation_observer_for_test, write_reserved_session_metadata,
    },
    session_store::ensure_runtime_dirs,
    types::RuntimeError,
};
#[cfg(not(target_os = "macos"))]
use std::ffi::OsString;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq)]
enum Dir {
    Sessions,
    Logs,
}
use Dir::{Logs, Sessions};

#[cfg(not(target_os = "macos"))]
fn non_unicode_object_leaf(session_id: &str) -> OsString {
    use std::os::unix::ffi::OsStringExt;

    let mut bytes = format!("{session_id}.object.sha256-").into_bytes();
    bytes.push(0xff);
    OsString::from_vec(bytes)
}

fn session_definition_metadata(
    registry_hash: &str,
    flow_definition_hash: &str,
) -> SessionDefinitionMetadata {
    SessionDefinitionMetadata {
        flow_definition_id: "smoke-flow".to_owned(),
        registry_hash: registry_hash.to_owned(),
        flow_definition_hash: flow_definition_hash.to_owned(),
        root_input: false,
    }
}

fn assert_bytes(path: impl AsRef<Path>, expected: &[u8]) {
    assert_eq!(fs::read(path).expect("file remains readable"), expected);
}

fn assert_unsafe_namespace_collision(error: RuntimeError, expected_session_id: &str) {
    match error {
        RuntimeError::ControlledStageFailures {
            operation: Some(operation),
            finalization: None,
            cleanup: Some(cleanup),
        } => {
            assert!(matches!(
                *operation,
                RuntimeError::SessionLogExists(session_id) if session_id == expected_session_id
            ));
            assert!(
                cleanup.to_string().contains("cannot safely remove"),
                "{cleanup}"
            );
        }
        other => panic!("unexpected reservation failure: {other}"),
    }
}

fn replace_owned_file_after_identity_check(moved_to: PathBuf, replacement: &'static [u8]) {
    set_owned_file_remove_observer(move |path| {
        fs::rename(path.diagnostic_path(), &moved_to)
            .expect("owned file moves after identity check");
        fs::write(path.diagnostic_path(), replacement).expect("foreign replacement writes");
    });
}

fn assert_terminal_after_release(
    workspace: &Path,
    reservation: &SessionReservation,
    observed: &Path,
    session_id: &str,
) {
    let before = fs::read(observed).expect("observed file readable");
    let replacement_ownership = SessionOwnershipLease::acquire(
        workspace,
        session_id,
        reservation.lock_path.diagnostic_path(),
    )
    .expect("another owner acquires the released session");
    let replacement_metadata =
        session_definition_metadata("sha256:replacement-registry", "sha256:replacement-flow");

    let write_error = write_reserved_session_metadata(reservation, Some(&replacement_metadata))
        .expect_err("released reservation must not rewrite metadata");
    let activation_error = reservation
        .activate()
        .expect_err("released reservation must not reactivate");

    assert!(
        write_error.to_string().contains("released"),
        "{write_error}"
    );
    assert!(
        activation_error.to_string().contains("released"),
        "{activation_error}"
    );
    assert_bytes(observed, &before);
    replacement_ownership
        .release()
        .expect("replacement owner releases");
}

#[test]
fn reservation_skips_a_marker_retained_after_its_availability_snapshot() {
    let workspace = empty_workspace("reservation-retained-marker");
    let anchored = AnchoredWorkspace::open(&workspace).expect("workspace opens");
    let dirs = ensure_runtime_dirs(&workspace).expect("runtime dirs");
    let marker = dirs.sessions.file("marker001.lock");
    let retained = marker.path.clone();
    set_candidate_pre_lease_observer_for_test(move || {
        open_or_create_anchored_session_marker(&marker).expect("concurrent marker created");
    });

    let candidate =
        reserve_unique_session_candidate_with_anchored_workspace(&anchored, "marker001")
            .expect("reservation skips the occupied base");
    assert_eq!(candidate.session_id, "marker001-2");
    materialize_session_candidate(&anchored, candidate)
        .expect("the next suffix materializes")
        .release_lock()
        .expect("reservation releases");
    assert!(retained.is_file(), "the retained marker is not changed");
}

#[test]
fn publish_race_collisions_reject_reservation_and_keep_foreign_members() {
    let cases: [(&str, &[(Dir, &str)]); 5] = [
        ("context001", &[(Logs, "context001.contexts.jsonl")]),
        (
            "segment001",
            &[
                (Sessions, "segment001.000002.jsonl"),
                (Logs, "segment001.contexts.jsonl"),
            ],
        ),
        ("segment003", &[(Sessions, "segment003.000002.jsonl")]),
        ("segment004", &[(Logs, "segment004.contexts.000002.jsonl")]),
        (
            "objectrace001",
            &[(Sessions, "objectrace001.object.sha256-invalid")],
        ),
    ];
    for (session_id, foreign) in cases {
        let workspace = empty_workspace(&format!("reservation-publish-race-{session_id}"));
        let dirs = ensure_runtime_dirs(&workspace).expect("runtime dirs");
        let (sessions, logs) = (&dirs.sessions.path, &dirs.logs.path);
        let dir_path = |dir| match dir {
            Sessions => sessions,
            Logs => logs,
        };

        let err = reserve_session_log_with_publish_observer(&workspace, session_id, || {
            for &(dir, leaf) in foreign {
                fs::write(dir_path(dir).join(leaf), leaf.as_bytes())
                    .expect("racing member written");
            }
        })
        .expect_err("publish-race collision must reject reservation");

        assert_unsafe_namespace_collision(err, session_id);
        for &(dir, leaf) in foreign {
            assert_bytes(dir_path(dir).join(leaf), leaf.as_bytes());
        }
        let context_leaf = format!("{session_id}.contexts.jsonl");
        let context_is_foreign = foreign
            .iter()
            .any(|&(dir, leaf)| dir == Logs && leaf == context_leaf);
        assert_eq!(logs.join(&context_leaf).exists(), context_is_foreign);
        assert_bytes(sessions.join(format!("{session_id}.jsonl")), b"");
        assert!(!sessions.join(format!("{session_id}.lock")).exists());
        assert!(!logs.join(format!("{session_id}.log")).exists());
    }
}

#[test]
fn reservation_rollback_never_unlinks_a_replacement_after_identity_check() {
    let workspace = empty_workspace("reservation-replacement-cleanup");
    let reservation =
        reserve_session_log(&workspace, "replacement001").expect("session reservation succeeds");
    let session_path = reservation.session_path.diagnostic_path().to_owned();
    let moved_owned_path = session_path.with_extension("owned");
    replace_owned_file_after_identity_check(moved_owned_path.clone(), b"foreign replacement");

    let err = reservation
        .cleanup()
        .expect_err("unsafe rollback cleanup must remain visible");

    assert!(err.to_string().contains("cannot safely remove"), "{err}");
    assert_bytes(&session_path, b"foreign replacement");
    assert_bytes(&moved_owned_path, b"");
    assert!(
        reservation.log_path.diagnostic_path().exists(),
        "owned log orphan remains inventory-visible"
    );
    assert!(
        reservation.context_path.diagnostic_path().exists(),
        "owned context orphan remains inventory-visible"
    );
    let next = reserve_session_log(&workspace, "replacement001")
        .expect("orphan inventory advances the unique reservation suffix");
    assert_eq!(next.session_id, "replacement001-2");
    next.simulate_abrupt_termination();
}

#[test]
fn unique_reservation_skips_orphan_namespaces() {
    let workspace = empty_workspace("reservation-orphan-inventory");
    let sessions = crate::tests::helpers::ensure_workspace_session_dir(&workspace);
    let logs = crate::tests::helpers::ensure_workspace_log_dir(&workspace);
    let sentinels = [
        (&sessions, "bundle001.000002.jsonl"),
        (&sessions, "bundle001-2.000007.jsonl"),
        (&logs, "bundle001-3.contexts.jsonl"),
        (&logs, "bundle001-4.contexts.000002.jsonl"),
        (&logs, "bundle001-5.contexts.000007.jsonl"),
        (&logs, "bundle001-6.log"),
        (&logs, "BUNDLE001-7.LOG"),
        (&sessions, "BUNDLE001-8.LOCK"),
        (&sessions, "bundle001-9.object.sha256-invalid"),
        (&sessions, "BUNDLE001-10.JSONL"),
        (&sessions, "BUNDLE001-11.000002.JSONL"),
        (&logs, "BUNDLE001-12.CONTEXTS.JSONL"),
        (&logs, "BUNDLE001-13.CONTEXTS.000002.JSONL"),
    ];
    for (directory, leaf) in &sentinels {
        let path = directory.join(leaf);
        fs::write(path, "").expect("orphan sentinel written");
    }
    let reservation =
        reserve_session_log(&workspace, "bundle001").expect("inventory skips orphan namespaces");

    assert_eq!(reservation.session_id, "bundle001-14");
    reservation.release_lock().expect("reservation rolls back");
    assert!(
        sentinels
            .iter()
            .all(|(directory, leaf)| directory.join(leaf).is_file())
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn unique_reservation_skips_a_non_unicode_object_namespace() {
    let workspace = empty_workspace("reservation-non-unicode-object-inventory");
    let object_path = crate::tests::helpers::ensure_workspace_session_dir(&workspace)
        .join(non_unicode_object_leaf("nonunicode001"));
    fs::write(&object_path, b"foreign object member").expect("object sentinel written");

    let reservation = reserve_session_log(&workspace, "nonunicode001")
        .expect("non-Unicode object namespace advances the candidate");

    assert_eq!(reservation.session_id, "nonunicode001-2");
    reservation.release_lock().expect("reservation rolls back");
    assert_bytes(&object_path, b"foreign object member");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn reservation_rejects_a_non_unicode_object_published_after_candidate_selection() {
    let workspace = empty_workspace("reservation-non-unicode-object-race");
    let dirs = ensure_runtime_dirs(&workspace).expect("runtime dirs");
    let object_path = dirs
        .sessions
        .path
        .join(non_unicode_object_leaf("nonunicode002"));

    let error = reserve_session_log_with_publish_observer(&workspace, "nonunicode002", || {
        fs::write(&object_path, b"foreign object member").expect("object sentinel written");
    })
    .expect_err("non-Unicode object namespace collision must reject reservation");

    assert!(error.to_string().contains("already exists"), "{error}");
    assert_bytes(&object_path, b"foreign object member");
}

#[cfg(target_os = "linux")]
#[test]
fn unique_reservation_skips_case_alias_symlink_locks() {
    use crate::runtime::session_candidates::suffixed_session_id;
    use std::os::unix::fs::symlink;

    let workspace = empty_workspace("reservation-lock-alias-inventory");
    let sessions = crate::tests::helpers::ensure_workspace_session_dir(&workspace);
    for ordinal in 1..=4 {
        let id = if ordinal == 1 {
            "bundle001".to_owned()
        } else {
            suffixed_session_id("bundle001", ordinal)
        };
        symlink(
            "missing",
            sessions.join(format!("{id}.lock").to_ascii_uppercase()),
        )
        .expect("case-alias lock symlink");
    }
    let reservation = reserve_session_log(&workspace, "bundle001")
        .expect("case aliases are inventoried on a case-sensitive host");

    assert_eq!(reservation.session_id, "bundle001-5");
    reservation.release_lock().expect("reservation rolls back");
}

#[test]
fn unique_reservation_never_allocates_an_occupied_id_with_probe_hints() {
    use std::os::unix::fs::symlink;

    let workspace = empty_workspace("reservation-occupied-probe");
    let sessions = crate::tests::helpers::ensure_workspace_session_dir(&workspace);
    let logs = crate::tests::helpers::ensure_workspace_log_dir(&workspace);
    fs::write(logs.join("probe001.log"), "").expect("metadata sentinel written");
    symlink("missing", sessions.join("probe001.jsonl")).expect("events symlink");
    symlink("missing", sessions.join("probe001-2.lock")).expect("lock symlink");

    let reservation =
        reserve_session_log(&workspace, "probe001").expect("occupied candidates are skipped");

    assert_eq!(reservation.session_id, "probe001-3");
    reservation.release_lock().expect("reservation rolls back");
}

#[test]
fn partial_cleanup_release_makes_the_reservation_terminal() {
    let workspace = empty_workspace("reservation-partial-release-terminal");
    let reservation =
        reserve_session_log(&workspace, "partialrelease001").expect("reservation succeeds");
    reservation.activate().expect("reservation activates");
    let marker_path = reservation.lock_path.diagnostic_path().to_owned();
    reservation
        .lock_path
        .remove()
        .expect("owned marker removes");
    fs::write(&marker_path, b"foreign marker").expect("foreign marker replaces ownership leaf");

    reservation
        .cleanup()
        .expect_err("marker replacement remains visible during cleanup");
    assert!(
        !session_ownership_is_active(&workspace, "partialrelease001")
            .expect("released authority reads")
    );

    assert_terminal_after_release(&workspace, &reservation, &marker_path, "partialrelease001");
}

#[test]
fn metadata_activation_rejects_a_replacement_after_parent_sync() {
    let workspace = empty_workspace("reservation-metadata-activation-replacement");
    let reservation = reserve_session_log(&workspace, "metadataactivate001")
        .expect("session reservation succeeds");
    let metadata_path = reservation.log_path.diagnostic_path().to_owned();
    let moved_reserved_log = metadata_path.with_extension("reserved.log");
    let moved_for_observer = moved_reserved_log.clone();
    let metadata_for_observer = metadata_path.clone();
    set_metadata_pre_activation_observer_for_test(move || {
        fs::rename(&metadata_for_observer, &moved_for_observer)
            .expect("reserved metadata moves after parent synchronization");
        fs::write(&metadata_for_observer, b"foreign replacement")
            .expect("replacement metadata writes before activation");
    });
    let metadata = session_definition_metadata("sha256:registry", "sha256:flow");
    let expected = session_log_metadata_text(Some(&metadata));

    let error = write_reserved_session_metadata(&reservation, Some(&metadata))
        .expect_err("replacement before activation must invalidate the reservation");

    assert!(error.to_string().contains("identity changed"), "{error}");
    assert_bytes(&metadata_path, b"foreign replacement");
    assert_bytes(&moved_reserved_log, expected.as_bytes());
}

#[test]
fn metadata_activation_rejects_a_lock_published_after_materialization() {
    let workspace = empty_workspace("reservation-late-lock-collision");
    let reservation =
        reserve_session_log(&workspace, "latelock001").expect("session reservation succeeds");
    let lock_path = reservation.lock_path.diagnostic_path().to_owned();
    fs::write(&lock_path, b"foreign marker").expect("foreign marker wins activation race");
    let metadata = session_definition_metadata("sha256:registry", "sha256:flow");

    let error = write_reserved_session_metadata(&reservation, Some(&metadata))
        .expect_err("late marker collision must reject activation");

    assert!(
        matches!(
            error,
            RuntimeError::ActiveSession {
                ref session_id,
                ref lock_path,
            } if session_id == "latelock001" && lock_path == reservation.lock_path.diagnostic_path()
        ),
        "{error}"
    );
    assert_bytes(&lock_path, b"foreign marker");
}

#[test]
fn reservation_rejects_a_non_file_session_leaf() {
    let workspace = empty_workspace("reservation-helper-edges");
    let session_dir = ensure_runtime_dirs(&workspace)
        .expect("runtime dirs created")
        .sessions
        .path;
    let directory_leaf = session_dir.join("dirleaf001.jsonl");
    let anchored = AnchoredWorkspace::open(&workspace).expect("workspace opens");
    let candidate =
        reserve_unique_session_candidate_with_anchored_workspace(&anchored, "dirleaf001")
            .expect("candidate reserves before collision");
    fs::create_dir(&directory_leaf).expect("directory session leaf created");

    let err = materialize_session_candidate(&anchored, candidate)
        .expect_err("directory session leaf must be rejected");

    assert!(matches!(
        err,
        RuntimeError::Protocol(message) if message.contains("must be a file")
    ));
}

#[test]
fn reserve_session_log_cleans_partial_files_on_late_reservation_errors() {
    for (session_id, log_conflict) in [("clean001", true), ("clean002", false)] {
        let workspace = empty_workspace(&format!("reserve-{session_id}-conflict"));
        let anchored = AnchoredWorkspace::open(&workspace).expect("workspace opens");
        let candidate =
            reserve_unique_session_candidate_with_anchored_workspace(&anchored, session_id)
                .expect("candidate reserves before collision");
        crate::tests::helpers::ensure_workspace_session_dir(&workspace);
        let conflict = if log_conflict {
            crate::tests::helpers::ensure_workspace_log_dir(&workspace);
            crate::tests::helpers::workspace_log_dir(&workspace).join(format!("{session_id}.log"))
        } else {
            crate::tests::helpers::workspace_session_dir(&workspace)
                .join(format!("{session_id}.lock"))
        };
        fs::write(conflict, "").expect("conflicting file written");

        materialize_session_candidate(&anchored, candidate)
            .expect_err("a late namespace conflict must fail reservation");

        assert!(
            !crate::tests::helpers::workspace_session_dir(&workspace)
                .join(format!("{session_id}.jsonl"))
                .exists()
        );
        if !log_conflict {
            assert!(
                !crate::tests::helpers::workspace_log_dir(&workspace)
                    .join(format!("{session_id}.log"))
                    .exists()
            );
        }
    }
}
