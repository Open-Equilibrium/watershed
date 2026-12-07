use super::super::helpers::{empty_workspace, reserve_session_log};
use crate::runtime::{
    digest::sha256_hex,
    fs_guards::{
        AnchoredFile, for_each_segmented_jsonl_line, read_anchored_file_with_limit,
        segmented_jsonl_files, segmented_jsonl_path,
    },
    session_store::open_runtime_dir,
    types::{
        CONTEXT_MANIFEST_STREAM_LIMITS, EVENT_STREAM_LIMITS, MAX_SESSION_OBJECT_BYTES,
        RuntimeError, SessionStreamLimits,
    },
};
use std::{fs, path::Path};

#[test]
fn rotated_stream_segments_and_objects_reject_hardlinks() {
    for kind in ["event", "context", "object"] {
        let workspace = empty_workspace(&format!("hardlinked-{kind}-read"));
        let reservation =
            reserve_session_log(&workspace, "hardlinkedread001").expect("session reserved");
        let target = workspace.join("hardlink-target");
        fs::write(&target, b"linked bytes\n").expect("hardlink target written");

        let result = match kind {
            "event" => linked_segment_read(&reservation.session_path, EVENT_STREAM_LIMITS, &target),
            "context" => linked_segment_read(
                &reservation.context_path,
                CONTEXT_MANIFEST_STREAM_LIMITS,
                &target,
            ),
            "object" => {
                let sessions = open_runtime_dir(&workspace, "sessions")
                    .expect("session object directory opens")
                    .expect("session object directory exists");
                let digest = sha256_hex(b"linked bytes\n");
                let object =
                    sessions.file(format!("{}.object.sha256-{digest}", reservation.session_id));
                fs::hard_link(&target, object.diagnostic_path()).expect("object linked");
                read_anchored_file_with_limit(&object, MAX_SESSION_OBJECT_BYTES).map(|_| ())
            }
            _ => unreachable!(),
        };
        let err = result.expect_err("hard-linked read must fail");
        assert!(
            matches!(err, RuntimeError::Protocol(message) if message.contains("hard-linked")),
            "{kind} hardlink was not rejected"
        );
        reservation.release_lock().expect("reservation rolls back");
        drop(reservation);
        fs::remove_dir_all(workspace).expect("workspace removed");
    }
}

fn linked_segment_read(
    base: &AnchoredFile,
    limits: SessionStreamLimits,
    target: &Path,
) -> Result<(), RuntimeError> {
    fs::write(base.diagnostic_path(), b"{}\n").expect("base segment completed");
    let segment = segmented_jsonl_path(base, 2).expect("segment path resolves");
    fs::hard_link(target, segment.diagnostic_path()).expect("segment linked");
    for_each_segmented_jsonl_line(base, limits, |_| Ok(())).map(|_| ())
}

#[test]
fn segmented_stream_rejects_invalid_layouts_and_reserved_names() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt as _};

    let mut cases: Vec<(&str, Vec<OsString>, &str)> = vec![
        (
            "event-segment-base-ordinal",
            vec!["segmentinvalid001.000001.jsonl".into()],
            "invalid segmented JSONL ordinal",
        ),
        (
            "event-segment-gap",
            vec!["segmentinvalid001.000003.jsonl".into()],
            "non-contiguous",
        ),
        (
            "event-segment-count",
            (2..=EVENT_STREAM_LIMITS.max_segments + 1)
                .map(|ordinal| format!("segmentinvalid001.{ordinal:06}.jsonl").into())
                .collect(),
            "segment count",
        ),
        (
            "short-reserved-ordinal",
            vec!["segmentinvalid001.abcdef.jsonl".into()],
            "malformed",
        ),
        (
            "long-reserved-ordinal",
            vec!["segmentinvalid001.1000000.jsonl".into()],
            "malformed",
        ),
    ];
    if cfg!(target_os = "linux") {
        cases.push((
            "non-utf8-reserved-name",
            vec![OsString::from_vec(b"segmentinvalid001.\xff.jsonl".to_vec())],
            "malformed",
        ));
    }
    for (label, names, expected) in cases {
        let workspace = empty_workspace(&format!("segment-invalid-{label}"));
        let reservation =
            reserve_session_log(&workspace, "segmentinvalid001").expect("session reserved");
        for name in names {
            let segment = reservation.session_path.parent.file(name);
            fs::write(segment.diagnostic_path(), b"\n").expect("invalid segment fixture writes");
        }

        let err = segmented_jsonl_files(&reservation.session_path, EVENT_STREAM_LIMITS)
            .expect_err("invalid segment layout is rejected");
        assert!(err.to_string().contains(expected), "{label}: {err}");
        reservation.release_lock().expect("reservation rolls back");
        drop(reservation);
        fs::remove_dir_all(workspace).expect("invalid segment workspace removed");
    }
}

#[test]
fn segmented_stream_rejects_case_aliased_names() {
    for base_alias in [true, false] {
        let workspace = empty_workspace(&format!("segment-case-alias-{base_alias}"));
        let reservation =
            reserve_session_log(&workspace, "segmentcase001").expect("session reserved");
        let canonical = if base_alias {
            reservation.session_path.clone()
        } else {
            segmented_jsonl_path(&reservation.session_path, 2).expect("segment path")
        };
        let alias = canonical.diagnostic_path().with_file_name(
            canonical
                .diagnostic_path()
                .file_name()
                .expect("stream name")
                .to_string_lossy()
                .to_ascii_uppercase(),
        );
        if base_alias && cfg!(target_os = "macos") {
            fs::rename(canonical.diagnostic_path(), &alias).expect("case-aliased base renamed");
        } else {
            fs::write(&alias, b"\n").expect("case-aliased stream file written");
        }

        let err = segmented_jsonl_files(&reservation.session_path, EVENT_STREAM_LIMITS)
            .expect_err("case-aliased stream file must be rejected");
        assert!(
            err.to_string().contains("non-canonical"),
            "base_alias={base_alias}: {err}"
        );
        reservation.release_lock().expect("reservation rolls back");
    }
}
