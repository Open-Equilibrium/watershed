use super::event_writer::support::{
    SyncProbe, assert_error_contains, enqueue_test_event, progress_writer, reserved_session,
};
use crate::runtime::{
    live_events::live_event_channel, segmented_appender::SessionLogAppender,
    serial_event_writer::EVENT_WRITER_BATCH_CAPACITY, session_reading::SessionEventReader,
    types::RuntimeError,
};
use proto::{EventEnvelope, EventType};
use std::{
    io::{self, Write},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

#[test]
fn finish_preserves_an_all_committed_batch_failure_and_final_sync_failure() {
    let (_workspace, reservation) =
        reserved_session("event-writer-all-committed-batch-failure", "hello001");
    let syncs = Arc::new(AtomicUsize::new(0));
    let (notifier, _receiver) = live_event_channel();
    let (mut writer, progress, _, appends) = progress_writer(
        &reservation,
        2,
        notifier,
        Some(Some(2)),
        None,
        Some(SyncProbe {
            count: Arc::clone(&syncs),
            failure: true,
        }),
    );
    let progress_jsonl = progress
        .iter()
        .map(|event| enqueue_test_event(&mut writer, event))
        .collect::<Vec<_>>();

    let err = writer
        .finish()
        .expect_err("append and final sync failures must both remain visible");
    assert_error_contains(&err, "injected batch append failure");
    assert_error_contains(&err, "injected batch sync failure");
    assert_eq!(
        appends.lock().expect("batch append probe lock").concat(),
        progress_jsonl.concat().into_bytes()
    );
    assert_eq!(syncs.load(Ordering::Relaxed), 1);

    reservation.release_lock().expect("reservation rolls back");
}

#[test]
fn progress_batches_stay_bounded_and_flush_before_semantic_events() {
    let (_workspace, reservation) = reserved_session("event-writer-batch-bound", "hello001");
    let (notifier, receiver) = live_event_channel();
    let (mut writer, progress, terminal, appends) = progress_writer(
        &reservation,
        EVENT_WRITER_BATCH_CAPACITY + 1,
        notifier,
        None,
        None,
        None,
    );

    let progress_jsonl = progress
        .iter()
        .map(|event| enqueue_test_event(&mut writer, event))
        .collect::<Vec<_>>();
    let terminal_jsonl = enqueue_test_event(&mut writer, &terminal);
    writer.finish().expect("writer finishes");

    let appends = appends.lock().expect("batch append probe lock");
    let (terminal_append, progress_appends) = appends.split_last().expect("appends exist");
    assert!(progress_appends.len() >= 2);
    assert!(progress_appends.iter().all(|batch| {
        batch.iter().filter(|byte| **byte == b'\n').count() <= EVENT_WRITER_BATCH_CAPACITY
    }));
    assert_eq!(
        progress_appends.concat(),
        progress_jsonl.concat().into_bytes()
    );
    assert_eq!(terminal_append, terminal_jsonl.as_bytes());
    assert_eq!(
        receiver
            .recv_timeout(Duration::from_millis(50))
            .expect("committed batch notifies")
            .highest_committed_sequence,
        terminal.sequence
    );
    reservation.release_lock().expect("reservation rolls back");
}

fn test_event(
    session_id: &str,
    event_id: &str,
    event_type: EventType,
    sequence: u64,
) -> EventEnvelope {
    let mut event = EventEnvelope::new(
        event_id,
        event_type,
        session_id,
        sequence,
        format!("2026-01-01T00:00:{:02}Z", sequence - 1),
        "flow-agent-cli",
        match event_type {
            EventType::SessionStarted => serde_json::json!({"reason":"test"}),
            EventType::MessageDelta => serde_json::json!({
                "content_delta": "test",
                "message_id": "message-test",
                "role": "assistant"
            }),
            _ => serde_json::json!({}),
        },
    );
    if event_type == EventType::MessageDelta {
        event.flow_id = Some("flow-test".to_owned());
    }
    event
}

fn test_event_pair(session_id: &str, second_type: EventType) -> [EventEnvelope; 2] {
    [
        test_event(session_id, "evt-first", EventType::SessionStarted, 1),
        test_event(session_id, "evt-second", second_type, 2),
    ]
}

#[test]
fn failed_batch_retains_a_complete_prefix_already_observed_by_a_reader() {
    let (workspace, reservation) =
        reserved_session("event-writer-visible-batch-prefix", "visibleprefix001");
    let [first, second] = test_event_pair("visibleprefix001", EventType::MessageDelta);
    let first_jsonl = first.canonical_jsonl().expect("first event serializes");
    let second_jsonl = second.canonical_jsonl().expect("second event serializes");
    let append_path = reservation.session_path.clone();
    let first_len = first_jsonl.len();
    let (prefix_visible, observe_prefix) = std::sync::mpsc::sync_channel(0);
    let (prefix_observed, continue_append) = std::sync::mpsc::sync_channel(0);
    let append = thread::spawn(move || {
        let mut appender = SessionLogAppender::open(&append_path).expect("appender opens");
        appender.append_native_batch_with(
            append_path.diagnostic_path(),
            &[first_jsonl.as_bytes(), second_jsonl.as_bytes()],
            |file, bytes| {
                file.write_all(&bytes[..first_len + 1])?;
                file.sync_all()?;
                prefix_visible.send(()).expect("reader is waiting");
                continue_append.recv().expect("reader observed prefix");
                Err(io::Error::other("injected second-event write failure"))
            },
            |file, retained_len| {
                file.set_len(retained_len)?;
                file.sync_all()
            },
        )
    });

    observe_prefix
        .recv()
        .expect("complete prefix becomes visible");
    let mut reader =
        SessionEventReader::open(&workspace, "visibleprefix001").expect("visible prefix opens");
    assert_eq!(
        reader
            .read_after(0)
            .expect("complete prefix is readable")
            .iter()
            .map(|event| event.sequence)
            .collect::<Vec<_>>(),
        [1]
    );
    prefix_observed.send(()).expect("append may finish");

    let failure = append
        .join()
        .expect("append thread joins")
        .expect_err("partial second event fails");
    assert_eq!(failure.committed_events, Some(1));
    assert!(matches!(
        failure.error,
        RuntimeError::Io { source, .. }
            if source.to_string().contains("injected second-event write failure")
    ));
    assert_eq!(
        reader
            .read_after(1)
            .expect("observed prefix remains authoritative"),
        Vec::new()
    );
    drop(reader);
    reservation.release_lock().expect("reservation rolls back");
}
