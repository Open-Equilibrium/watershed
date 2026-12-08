use super::event_writer::support::{
    SyncProbe, assert_error_contains, enqueue_test_event, progress_writer, reserved_session,
    reserved_writer_start,
};
use crate::runtime::{
    event_writer::{RuntimeEventSink, SerialSessionWriter},
    live_events::{LiveEventReceiveError, live_event_channel},
    segmented_appender::EventLogAppender,
    serial_event_writer::EVENT_WRITER_BATCH_CAPACITY,
    stage_results::reconcile_controlled_stages,
    types::RuntimeError,
};
use proto::{EventEnvelope, EventType};
use std::{
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

struct PanicAppender {
    panic_on_sync: bool,
}

impl EventLogAppender for PanicAppender {
    fn append(&mut self, _path: &Path, _bytes: &[u8]) -> Result<(), RuntimeError> {
        if !self.panic_on_sync {
            panic!("injected append panic");
        }
        Ok(())
    }

    fn sync(&mut self, _path: &Path) -> Result<(), RuntimeError> {
        if self.panic_on_sync {
            panic!("injected shutdown sync panic");
        }
        Ok(())
    }
}

fn assert_writer_panic_causes(error: &RuntimeError) {
    assert_error_contains(error, "session event writer channel closed unexpectedly");
    assert_error_contains(error, "session event writer panicked");
}

#[test]
fn append_panic_remains_visible_with_operation_and_cleanup_failures() {
    let (_workspace, reservation) = reserved_session("event-writer-panic-stages", "panicstages001");
    reservation.activate().expect("reservation activates");
    let mut writer = SerialSessionWriter::start_with_appender(
        reserved_writer_start(&reservation, None),
        PanicAppender {
            panic_on_sync: false,
        },
    )
    .expect("writer starts");
    let event = test_event("panicstages001", "evt-first", EventType::SessionStarted, 1);
    let jsonl = event.canonical_jsonl().expect("event serializes");
    let operation = writer.commit(&event, &jsonl, None);
    let finalization = writer.finish();
    reservation
        .lock_path
        .remove()
        .expect("owned lock removed externally");
    fs::create_dir(reservation.lock_path.diagnostic_path())
        .expect("directory blocks ownership cleanup");

    let err = reconcile_controlled_stages(operation, finalization, reservation.cleanup())
        .expect_err("operation, panic, and cleanup failures must remain visible");
    assert_writer_panic_causes(&err);
    assert_error_contains(&err, "ownership cleanup failed");

    fs::remove_dir(reservation.lock_path.diagnostic_path())
        .expect("cleanup blocker directory removed");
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

#[test]
fn failed_progress_batch_retains_and_notifies_only_its_complete_prefix() {
    for readable_prefix in [Some(0), Some(1), None] {
        let (_workspace, reservation) = reserved_session(
            &format!(
                "event-writer-batch-failure-{}",
                readable_prefix.map_or("invalid".to_owned(), |count| count.to_string())
            ),
            "hello001",
        );
        let syncs = Arc::new(AtomicUsize::new(0));
        let (notifier, receiver) = live_event_channel();
        let (mut writer, progress, terminal, appends) = progress_writer(
            &reservation,
            2,
            notifier,
            Some(readable_prefix),
            None,
            Some(SyncProbe {
                count: Arc::clone(&syncs),
                failure: false,
            }),
        );
        let progress_jsonl = progress
            .iter()
            .map(|event| enqueue_test_event(&mut writer, event))
            .collect::<Vec<_>>();

        let error = writer
            .commit(
                &terminal,
                &terminal.canonical_jsonl().expect("terminal serializes"),
                None,
            )
            .expect_err("batch suffix failure blocks the terminal event");

        assert_error_contains(&error, "injected batch append failure");
        assert_error_contains(
            &error,
            "event discarded after a prior session writer failure",
        );
        assert_eq!(
            appends.lock().expect("batch append probe lock").concat(),
            progress_jsonl[..readable_prefix.unwrap_or(0)]
                .concat()
                .into_bytes()
        );
        if let Some(last) = readable_prefix.and_then(|count| count.checked_sub(1)) {
            assert_eq!(
                receiver
                    .recv_timeout(Duration::from_millis(50))
                    .expect("retained prefix notifies")
                    .highest_committed_sequence,
                progress[last].sequence
            );
        } else {
            assert_eq!(
                receiver.recv_timeout(Duration::from_millis(10)),
                Err(LiveEventReceiveError::Timeout)
            );
        }
        writer.finish().expect("failed writer shuts down cleanly");
        assert_eq!(
            syncs.load(Ordering::Relaxed),
            usize::from(readable_prefix == Some(1)),
            "only a retained complete prefix requires a final sync"
        );
        reservation.release_lock().expect("reservation rolls back");
    }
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
