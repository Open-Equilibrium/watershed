use super::super::{
    super::helpers::{empty_workspace, reserve_session_log},
    support::compiled_context_checkpoint,
};
use crate::runtime::{
    context::{ContextManifest, ContextManifestCheckpoint, ContextObject},
    context_persistence::{ContextManifestWriter, SessionObjectWriter, ensure_session_object_size},
    digest::sha256_hex,
    session_bundle::ensure_session_object_total,
    session_lock::SessionReservation,
    session_store::ensure_runtime_dirs,
    types::{MAX_SESSION_OBJECT_BYTES, MAX_SESSION_OBJECT_TOTAL_BYTES, MAX_SESSION_OBJECTS},
};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

fn context_object(bytes: &[u8]) -> ContextObject {
    ContextObject {
        digest: sha256_hex(bytes),
        bytes: bytes.to_vec(),
    }
}

fn object_path(workspace: &Path, session_id: &str, digest: &str) -> PathBuf {
    crate::tests::helpers::workspace_session_dir(workspace)
        .join(format!("{session_id}.object.sha256-{digest}"))
}

fn open_writer(reservation: &SessionReservation) -> SessionObjectWriter {
    SessionObjectWriter::open(
        reservation.session_path.parent.clone(),
        &reservation.session_id,
    )
    .expect("object writer opens")
}

fn session_entries(workspace: &Path) -> BTreeSet<OsString> {
    fs::read_dir(crate::tests::helpers::workspace_session_dir(workspace))
        .expect("session directory reads")
        .map(|entry| entry.expect("entry reads").file_name())
        .collect()
}

#[test]
fn session_object_namespace_rejects_case_aliases() {
    let workspace = empty_workspace("session-object-case-alias");
    let sessions = ensure_runtime_dirs(&workspace)
        .expect("runtime dirs")
        .sessions;
    let session_id = "objectcase001";
    let alias = format!("{session_id}.object.sha256-{}", "0".repeat(64)).to_ascii_uppercase();
    fs::write(sessions.path.join(alias), b"x").expect("case-aliased object written");

    let err = SessionObjectWriter::open(sessions.clone(), session_id)
        .err()
        .expect("case-aliased object must not be counted");
    assert!(err.to_string().contains("non-canonical"), "{err}");
    let reservation = reserve_session_log(&workspace, session_id)
        .expect("case-aliased namespace advances the reservation candidate");
    assert_eq!(reservation.session_id, "objectcase001-2");
    reservation.release_lock().expect("reservation rolls back");
}

#[test]
fn session_object_writer_enforces_the_unique_object_count_boundary() {
    let workspace = empty_workspace("session-object-count-boundary");
    let reservation = reserve_session_log(&workspace, "objectcount001").expect("session reserved");
    let existing = context_object(b"existing object");
    fs::write(
        object_path(&workspace, &reservation.session_id, &existing.digest),
        &existing.bytes,
    )
    .expect("existing object writes");
    let new = context_object(b"new object");

    let mut full = open_writer(&reservation);
    full.seed_published_inventory_for_test(MAX_SESSION_OBJECTS, Some(&existing.digest));
    full.persist(&existing)
        .expect("an existing digest is allowed at the object limit");

    let before_entries = session_entries(&workspace);
    let mut write_attempted = false;
    let count_error = full
        .persist_with(&new, |_path, _bytes| {
            write_attempted = true;
            Ok(())
        })
        .expect_err("a new digest above the object limit is rejected");
    assert!(
        count_error.to_string().contains("object count exceeds max"),
        "{count_error}"
    );
    assert!(!write_attempted, "count rejection precedes the callback");
    assert_eq!(
        session_entries(&workspace),
        before_entries,
        "no temp path is created"
    );

    let mut one_slot = open_writer(&reservation);
    one_slot.seed_published_inventory_for_test(MAX_SESSION_OBJECTS - 1, Some(&existing.digest));
    one_slot
        .persist(&new)
        .expect("one new digest is allowed below the object limit");
    assert_eq!(one_slot.object_count, MAX_SESSION_OBJECTS);

    reservation.release_lock().expect("reservation rolls back");
}

#[test]
fn context_object_publication_syncs_the_retained_directory() {
    let workspace = empty_workspace("session-object-retained-sync");
    let reservation = reserve_session_log(&workspace, "objectsync001").expect("session reserved");
    let sessions = crate::tests::helpers::workspace_session_dir(&workspace);
    let moved = sessions.with_file_name("sessions-moved");
    let mut writer = open_writer(&reservation);
    fs::rename(&sessions, &moved).expect("sessions directory moves");
    fs::write(&sessions, b"replacement").expect("replacement takes the old path");
    let object = context_object(b"retained sync object");

    writer
        .persist(&object)
        .expect("publication syncs the retained directory, not the pathname");

    fs::remove_file(&sessions).expect("replacement removes");
    fs::rename(&moved, &sessions).expect("sessions directory returns");
    assert!(object_path(&workspace, &reservation.session_id, &object.digest).is_file());
    reservation.release_lock().expect("reservation rolls back");
}

#[test]
fn invalid_context_checkpoints_fail_before_any_publication() {
    let mut invalid_object = compiled_context_checkpoint("invalid-object-batch", 1);
    invalid_object
        .objects
        .last_mut()
        .expect("context has objects")
        .bytes = b"invalid context object".to_vec();
    let mut missing_reference = compiled_context_checkpoint("context-object-reference-missing", 1);
    missing_reference.objects.clear();
    let mut mismatched_reference =
        compiled_context_checkpoint("context-object-reference-mismatch", 1);
    mismatched_reference.objects = vec![context_object(b"different context object")];
    let association = "object references do not match supplied objects";
    let cases = [
        (
            "context-object-invalid-checkpoint",
            "ordinal 2",
            ContextManifestCheckpoint {
                manifest: ContextManifest {
                    line: "{\"turn\":2}\n".to_owned(),
                },
                objects: vec![context_object(b"unreferenced context object")],
                ordinal: 2,
            },
        ),
        (
            "context-object-invalid-batch",
            "content hash",
            invalid_object,
        ),
        (
            "context-object-reference-missing",
            association,
            missing_reference,
        ),
        (
            "context-object-reference-mismatch",
            association,
            mismatched_reference,
        ),
    ];

    for (label, expected_error, checkpoint) in cases {
        let workspace = empty_workspace(label);
        let reservation =
            reserve_session_log(&workspace, "objectinvalid001").expect("session reserved");
        let mut writer = ContextManifestWriter::open_for_session(
            &reservation.context_path,
            reservation.session_path.parent.clone(),
            &reservation.session_id,
        )
        .expect("context writer opens");
        let accounted_bytes = writer
            .object_writer
            .as_ref()
            .expect("object writer exists")
            .accounted_bytes;

        let error = writer
            .persist(&reservation.context_path, &checkpoint)
            .expect_err("invalid checkpoint rejects before publication");

        assert!(
            error.to_string().contains(expected_error),
            "{label}: {error}"
        );
        assert_eq!(
            fs::read(reservation.context_path.diagnostic_path()).expect("manifest reads"),
            b"",
            "{label}"
        );
        for object in &checkpoint.objects {
            assert!(
                !object_path(&workspace, &reservation.session_id, &object.digest).exists(),
                "{label}: no object is persisted"
            );
        }
        assert_eq!(
            writer
                .object_writer
                .as_ref()
                .expect("object writer exists")
                .accounted_bytes,
            accounted_bytes,
            "{label}"
        );
        drop(writer);
        reservation.release_lock().expect("reservation rolls back");
    }
}

#[test]
fn session_object_limits_accept_exact_values_and_reject_excess() {
    for (label, result, accepted) in [
        (
            "object exact",
            ensure_session_object_size("digest", MAX_SESSION_OBJECT_BYTES),
            true,
        ),
        (
            "object excess",
            ensure_session_object_size("digest", MAX_SESSION_OBJECT_BYTES + 1),
            false,
        ),
        (
            "aggregate exact",
            ensure_session_object_total(MAX_SESSION_OBJECT_TOTAL_BYTES),
            true,
        ),
        (
            "aggregate excess",
            ensure_session_object_total(MAX_SESSION_OBJECT_TOTAL_BYTES + 1),
            false,
        ),
    ] {
        assert_eq!(result.is_ok(), accepted, "{label}: {result:?}");
    }
}
