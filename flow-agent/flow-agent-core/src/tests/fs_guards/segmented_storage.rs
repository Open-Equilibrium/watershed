use super::super::helpers::{empty_workspace, reserve_session_log};
use crate::runtime::{
    fs_guards::{segmented_jsonl_files, segmented_jsonl_path},
    types::EVENT_STREAM_LIMITS,
};
use std::fs;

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
