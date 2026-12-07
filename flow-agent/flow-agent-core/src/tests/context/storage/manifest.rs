use super::super::{
    super::helpers::{empty_workspace, reserve_session_log},
    support::compiled_context_checkpoint,
};
use crate::runtime::{
    context::ensure_context_manifest_growth_within_limit,
    context_persistence::ContextManifestWriter,
    types::{MAX_SESSION_CONTEXT_MANIFEST_BYTES, RuntimeError},
};
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

fn assert_invalid_manifest_does_not_publish(label: &str, line: String, expected_error: &str) {
    let workspace = empty_workspace(label);
    let reservation = reserve_session_log(&workspace, label).expect("session reserved");
    let mut checkpoint = compiled_context_checkpoint("manifest-write-validation", 1);
    checkpoint.manifest.line = line;
    let object_path = crate::tests::helpers::workspace_session_dir(&workspace).join(format!(
        "{}.object.sha256-{}",
        reservation.session_id, checkpoint.objects[0].digest
    ));
    let mut writer = ContextManifestWriter::open_for_session(
        &reservation.context_path,
        reservation.session_path.parent.clone(),
        &reservation.session_id,
    )
    .expect("context writer opens");

    let error = writer
        .persist(&reservation.context_path, &checkpoint)
        .expect_err("invalid context manifests fail before publication");

    assert!(error.to_string().contains(expected_error), "{error}");
    assert_eq!(
        fs::read(reservation.context_path.diagnostic_path()).expect("manifest reads"),
        b""
    );
    assert!(!object_path.exists());
    drop(writer);
    reservation.release_lock().expect("reservation rolls back");
}

#[test]
fn context_manifest_writer_rejects_invalid_lines_before_publication() {
    let checkpoint = compiled_context_checkpoint("manifest-write-validation", 1);
    let value: serde_json::Value =
        serde_json::from_str(&checkpoint.manifest.line).expect("manifest parses");
    let mut pretty = serde_json::to_string_pretty(&value).expect("manifest pretty-prints");
    pretty.push('\n');
    let mut mismatched = value.clone();
    mismatched["ordered_sources"][0]["projection_hash"] = serde_json::json!("0".repeat(64));
    let mut hash_mismatch = proto::canonical_json(&mismatched).expect("manifest canonicalizes");
    hash_mismatch.push('\n');

    for (label, line, expected) in [
        ("manifestnoncanonical001", pretty, "not canonical JSONL"),
        (
            "manifesthashmismatch001",
            hash_mismatch,
            "projection_hash does not match object_uri",
        ),
    ] {
        assert_invalid_manifest_does_not_publish(label, line, expected);
    }
}

#[test]
fn context_manifest_growth_is_visible_through_the_existing_file() {
    let workspace = empty_workspace("context-manifest-append");
    let reservation =
        reserve_session_log(&workspace, "manifestappend001").expect("session reserved");
    let manifests = [1, 2].map(|turn| compiled_context_checkpoint(&turn.to_string(), turn));
    let mut writer = ContextManifestWriter::open(&reservation.context_path)
        .expect("context manifest writer opens");
    writer
        .persist(&reservation.context_path, &manifests[0])
        .expect("first manifest persists");
    let mut observed =
        fs::File::open(reservation.context_path.diagnostic_path()).expect("manifest stream opens");

    writer
        .appender
        .append_native_batch_with(
            reservation.context_path.diagnostic_path(),
            &[manifests[1].manifest.line.as_bytes()],
            |file, bytes| {
                file.write_all(&bytes[..5])?;
                Err(io::Error::other("injected context append failure"))
            },
            |file, retained_len| {
                file.set_len(retained_len)?;
                file.sync_all()
            },
        )
        .expect_err("partial context append fails");
    for manifest in [&manifests[1], &manifests[1]] {
        writer
            .persist(&reservation.context_path, manifest)
            .expect("manifest append or recovery sync succeeds");
    }

    let mut text = String::new();
    observed
        .read_to_string(&mut text)
        .expect("existing file remains readable");
    assert_eq!(
        text,
        format!(
            "{}{}",
            manifests[0].manifest.line, manifests[1].manifest.line
        )
    );
    drop(observed);
    drop(writer);
    reservation.release_lock().expect("reservation rolls back");
}

fn overwrite_estimator_id_in_place(path: &Path, line: &str) {
    let marker = "\"estimator_id\":\"";
    let offset = line.find(marker).expect("manifest records its estimator") + marker.len();
    let byte = line.as_bytes()[offset];
    let mut file = fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("context manifest opens for external mutation");
    file.seek(SeekFrom::Start(offset as u64))
        .expect("estimator byte is addressable");
    file.write_all(&[if byte == b'x' { b'y' } else { b'x' }])
        .expect("earlier context manifest changes in place");
}

#[test]
fn persisting_after_same_length_edit_fails_at_finish() {
    let workspace = empty_workspace("context-manifest-finish-rescan");
    let reservation =
        reserve_session_log(&workspace, "manifestfinish001").expect("session reserved");
    let manifests = [1, 2, 3].map(|turn| compiled_context_checkpoint(&turn.to_string(), turn));
    let mut writer = ContextManifestWriter::open(&reservation.context_path)
        .expect("context manifest writer opens");
    for manifest in &manifests[..2] {
        writer
            .persist(&reservation.context_path, manifest)
            .expect("manifest persists");
    }
    overwrite_estimator_id_in_place(
        reservation.context_path.diagnostic_path(),
        &manifests[0].manifest.line,
    );
    writer
        .persist(&reservation.context_path, &manifests[2])
        .expect("an intact last record persists without rescanning earlier records");

    let error = writer
        .finish(&reservation.context_path)
        .expect_err("finishing the Run rescans the stream and fails closed");

    assert!(error.to_string().contains("changed outside"), "{error}");
    drop(writer);
    reservation.release_lock().expect("reservation rolls back");
}

#[test]
fn context_manifest_stream_enforces_its_aggregate_limit() {
    let limit =
        usize::try_from(MAX_SESSION_CONTEXT_MANIFEST_BYTES).expect("manifest limit fits usize");
    assert_eq!(
        ensure_context_manifest_growth_within_limit(Path::new("contexts.jsonl"), limit - 1, 1)
            .expect("the exact limit is accepted"),
        MAX_SESSION_CONTEXT_MANIFEST_BYTES
    );
    assert!(matches!(
        ensure_context_manifest_growth_within_limit(Path::new("contexts.jsonl"), limit, 1),
        Err(RuntimeError::Protocol(message)) if message.contains("context manifest size")
    ));
}
