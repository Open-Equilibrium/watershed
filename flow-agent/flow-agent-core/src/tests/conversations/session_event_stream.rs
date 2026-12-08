use super::super::{
    helpers::{empty_workspace, session_event_line},
    support::append_session_log_line,
    test_support::TempWorkspace,
};
use crate::runtime::{
    session_reading::SessionEventReader,
    types::{EVENT_STREAM_LIMITS, MAX_SESSION_SEGMENT_BYTES, RuntimeError},
};
use proto::{EventEnvelope, EventType};
use std::{fs, io, io::Write, path::PathBuf};

fn reader_fixture(
    workspace_name: &str,
    session_id: &str,
) -> (TempWorkspace, PathBuf, String, String, SessionEventReader) {
    let workspace = empty_workspace(workspace_name);
    let session_dir = crate::tests::helpers::ensure_workspace_session_dir(&workspace);
    let path = session_dir.join(format!("{session_id}.jsonl"));
    let started = session_event_line(session_id, "evt-started", EventType::SessionStarted, 1);
    let completed = session_event_line(session_id, "evt-completed", EventType::SessionCompleted, 2);
    fs::write(&path, &started).expect("initial event written");
    let reader = SessionEventReader::open(&workspace, session_id).expect("reader opens");
    (workspace, path, started, completed, reader)
}

fn assert_protocol_contains(result: Result<Vec<EventEnvelope>, RuntimeError>, expected: &str) {
    let error = result.expect_err("reader must reject invalid authoritative state");
    match error {
        RuntimeError::Protocol(message) => {
            assert!(message.contains(expected), "{message}");
        }
        other => panic!("expected protocol error, got {other}"),
    }
}

fn sequences(events: &[EventEnvelope]) -> Vec<u64> {
    events.iter().map(|event| event.sequence).collect()
}

#[test]
fn reader_open_rejects_invalid_ids_and_missing_authoritative_logs() {
    let workspace = empty_workspace("tail-open-boundary");
    assert!(matches!(
        SessionEventReader::open(&workspace, "../escape"),
        Err(RuntimeError::Usage(_))
    ));
    assert!(matches!(
        SessionEventReader::open(&workspace, "missing001"),
        Err(RuntimeError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound
    ));
    crate::tests::helpers::ensure_workspace_session_dir(&workspace);
    assert!(matches!(
        SessionEventReader::open(&workspace, "missing001"),
        Err(RuntimeError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound
    ));
}

#[test]
fn incremental_reader_enforces_the_event_segment_limits() {
    let (_workspace, path, _started, _completed, mut reader) =
        reader_fixture("tail-aggregate-limit", "tailaggregatelimit001");
    assert_eq!(reader.read_after(0).expect("prefix reads").len(), 1);

    let second = path.with_file_name("tailaggregatelimit001.000002.jsonl");
    let oversized = fs::File::create(&second).expect("oversized segment created");
    oversized
        .set_len(MAX_SESSION_SEGMENT_BYTES + 1)
        .expect("oversized sparse segment sized");
    assert_protocol_contains(reader.read_incremental_after(1), "read size exceeds max");
    fs::remove_file(second).expect("oversized segment removed");

    let excess_ordinal = EVENT_STREAM_LIMITS.max_segments + 1;
    let excess = path.with_file_name(format!("tailaggregatelimit001.{excess_ordinal:06}.jsonl"));
    fs::write(excess, b"\n").expect("excess segment written");

    assert_protocol_contains(reader.read_after(1), "segment count exceeds max");
}

#[test]
fn replay_and_reader_reject_lossy_null_envelope_metadata() {
    let (_workspace, path, started, completed, mut reader) =
        reader_fixture("tail-null-envelope", "tailnull001");
    let mut started: serde_json::Value =
        serde_json::from_str(started.trim_end()).expect("start event parses");
    started["correlation_id"] = serde_json::Value::Null;
    let started = format!(
        "{}\n",
        proto::canonical_json(&started).expect("null event canonicalizes")
    );
    fs::write(&path, format!("{started}{completed}")).expect("null stream written");

    assert_protocol_contains(
        reader.read_after(0),
        "correlation_id must not be null in protocol v0",
    );
}

#[test]
fn reader_rejects_partial_non_final_segments_and_recovers() {
    let (_workspace, path, started, completed, mut reader) =
        reader_fixture("tail-partial-segment", "tailsegment001");
    let session_dir = path.parent().expect("session path has parent");
    let second_path = session_dir.join("tailsegment001.000002.jsonl");
    let third_path = session_dir.join("tailsegment001.000003.jsonl");
    fs::write(&path, started.trim_end_matches('\n')).expect("partial first segment written");
    fs::write(&second_path, "").expect("second segment written");
    assert_protocol_contains(reader.read_after(0), "non-final segment must end with LF");

    fs::write(&path, &started).expect("first segment repaired");
    fs::remove_file(&second_path).expect("empty second segment removed");
    assert_eq!(
        reader.read_after(0).expect("repaired prefix reads").len(),
        1
    );
    fs::write(&second_path, "").expect("empty second segment written");
    fs::write(&third_path, &completed).expect("valid third segment written");
    assert_protocol_contains(
        reader.read_incremental_after(1),
        "non-final segment must end with LF",
    );
    fs::write(&second_path, completed.trim_end_matches('\n'))
        .expect("partial second segment written");
    fs::write(&third_path, "").expect("third segment written");
    assert_protocol_contains(
        reader.read_incremental_after(1),
        "non-final segment must end with LF",
    );
    fs::write(&second_path, &completed).expect("second segment repaired");
    let recovered = reader
        .read_incremental_after(1)
        .expect("repaired segment reads");
    assert_eq!(sequences(&recovered), [2]);
}

#[test]
fn reader_rejects_invalid_utf8_in_full_and_incremental_reads() {
    let (_workspace, path, started, completed, mut reader) =
        reader_fixture("tail-invalid-utf8", "tailutf8001");
    let mut invalid_stream = started.as_bytes().to_vec();
    invalid_stream.extend_from_slice(&[0xff, b'\n']);
    fs::write(&path, &invalid_stream).expect("invalid UTF-8 stream written");
    assert_protocol_contains(reader.read_after(0), "not valid UTF-8");
    fs::write(&path, &started).expect("invalid full stream repaired");
    assert_eq!(
        reader.read_after(0).expect("repaired prefix reads").len(),
        1
    );

    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .expect("session log opens for append");
    file.write_all(&[0xff, b'\n'])
        .expect("invalid UTF-8 suffix written");
    assert_protocol_contains(reader.read_incremental_after(1), "not valid UTF-8");
    drop(file);
    fs::write(&path, &started).expect("invalid suffix removed");
    append_session_log_line(&path, &completed).expect("valid terminal event appended");
    let recovered = reader
        .read_incremental_after(1)
        .expect("reader recovers after invalid UTF-8 is removed");
    assert_eq!(sequences(&recovered), [2]);
}

#[test]
fn reader_rejects_cursors_ahead_of_authoritative_history_and_recovers() {
    let (_workspace, path, _started, completed, mut reader) =
        reader_fixture("tail-cursor-ahead", "tailcursorahead001");
    assert_protocol_contains(
        reader.read_after(2),
        "no longer contains processed sequence 2",
    );
    assert_eq!(
        reader.read_after(0).expect("valid cursor recovers").len(),
        1
    );

    append_session_log_line(&path, &completed).expect("terminal event appended");
    assert_protocol_contains(
        reader.read_incremental_after(3),
        "no longer contains processed sequence 3",
    );
    let recovered = reader
        .read_incremental_after(1)
        .expect("valid cursor recovers");
    assert_eq!(sequences(&recovered), [2]);
}

#[test]
fn reader_rejects_partial_bytes_after_a_terminal_event() {
    let (workspace, path, started, completed, mut reader) =
        reader_fixture("tail-terminal-partial", "tailterminalpartial001");
    fs::write(path.with_extension("lock"), b"").expect("session lock written");
    assert_eq!(reader.read_after(0).expect("initial event reads").len(), 1);
    append_session_log_line(&path, &format!("{completed}partial"))
        .expect("terminal partial suffix written");

    assert_protocol_contains(
        reader.read_incremental_after(1),
        "partial line after a terminal event",
    );
    let mut fresh_reader =
        SessionEventReader::open(&workspace, "tailterminalpartial001").expect("reader opens");
    assert_protocol_contains(
        fresh_reader.read_after(0),
        "partial line after a terminal event",
    );
    fs::write(&path, format!("{started}{completed}")).expect("uncommitted partial suffix removed");
    assert_eq!(
        reader
            .read_incremental_after(1)
            .expect("reader recovers after uncommitted suffix removal")
            .len(),
        1
    );
}
