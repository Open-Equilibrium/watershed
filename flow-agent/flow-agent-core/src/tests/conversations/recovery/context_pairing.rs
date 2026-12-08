use super::super::super::helpers::empty_workspace;
use super::super::create_review_run;
use super::super::recovery_fixtures::{
    context_only_recovery_fixture, fill_event_segments_after_base, message_completed_event,
    message_delta_batch, message_prefix_events,
};
use super::{catch_up_after, open_event_recovery, review_run_dir};
use crate::runtime::{
    context::{ContextManifest, ContextManifestCheckpoint},
    conversations::{
        ConversationEventWriter, MAX_CONVERSATION_SEGMENT_BYTES,
        set_conversation_batch_append_error_after_commit_for_path_for_test,
        set_conversation_file_sync_error_for_path_for_test,
    },
    event_writer::RuntimeEventSink,
    live_events::live_event_channel,
    productive_capacity::ProductiveDispatchReservation,
};
use proto::{EventEnvelope, EventType};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Seek, SeekFrom},
    time::Duration,
};

fn replay_prefix(writer: &mut ConversationEventWriter, events: &[EventEnvelope]) {
    for event in events {
        let canonical = event.canonical_jsonl().expect("prefix event canonicalizes");
        writer
            .commit(event, &canonical, None)
            .expect("event prefix replays");
    }
}

#[test]
fn readable_context_only_repair_notifies_despite_cleanup_or_sync_failure() {
    for case in ["event-sync", "append-cleanup"] {
        let (workspace, prefix, event, checkpoint) = context_only_recovery_fixture(
            &format!("conversation-failed-repair-notification-{case}"),
            false,
        );
        let run = review_run_dir(&workspace, "review-1");
        let events_path = run.join("events.jsonl");
        let contexts_before = fs::read(run.join("contexts.jsonl")).expect("context prefix reads");
        let (notifier, receiver) = live_event_channel();
        let mut resumed = ConversationEventWriter::open_for_recovery(
            &workspace,
            "review",
            "review-1",
            false,
            Some(notifier),
        )
        .expect("recovery writer opens");
        replay_prefix(&mut resumed, &prefix);

        assert_eq!(
            receiver.highest_committed_sequence(),
            0,
            "replayed prefix stays silent"
        );
        match case {
            "append-cleanup" => {
                set_conversation_batch_append_error_after_commit_for_path_for_test(&events_path)
            }
            "event-sync" => set_conversation_file_sync_error_for_path_for_test(
                &events_path,
                io::ErrorKind::Other,
            ),
            _ => unreachable!("closed repair failure matrix"),
        }
        let canonical = event.canonical_jsonl().expect("completion canonicalizes");
        let error = resumed
            .commit(&event, &canonical, Some(checkpoint.clone()))
            .expect_err("repair failure is reported");
        assert!(
            error.to_string().contains(if case == "append-cleanup" {
                "injected conversation batch append failure"
            } else {
                "injected conversation file synchronization failure"
            }),
            "{error}"
        );
        resumed
            .commit(&event, &canonical, Some(checkpoint))
            .expect_err("failed repair stops later events");
        resumed.finish().expect_err("finish retains repair failure");
        let events = fs::read_to_string(&events_path).expect("repaired events read");
        assert_eq!(events.matches(&canonical).count(), 1);
        assert_eq!(
            fs::read(run.join("contexts.jsonl")).expect("context prefix reads"),
            contexts_before
        );
        assert_eq!(
            catch_up_after(
                &workspace,
                prefix.last().expect("prefix exists").sequence,
                receiver.highest_committed_sequence(),
            ),
            canonical,
            "readable repair reaches bounded final catch-up"
        );
        assert_eq!(receiver.highest_committed_sequence(), event.sequence);
        assert_eq!(
            receiver
                .recv_timeout(Duration::from_millis(50))
                .expect("readable repair notifies")
                .highest_committed_sequence,
            event.sequence
        );
        assert!(
            receiver.recv_timeout(Duration::from_millis(50)).is_err(),
            "stopped retry must not notify"
        );
    }
}

#[test]
fn context_only_recovery_rejects_every_non_exact_pair_without_appending() {
    for case in ["missing", "mismatched", "wrong-event", "extra-context"] {
        let (workspace, prefix, mut event, checkpoint) = context_only_recovery_fixture(
            &format!("conversation-context-only-recovery-{case}"),
            case == "extra-context",
        );
        let events_path = review_run_dir(&workspace, "review-1").join("events.jsonl");
        let events_before = fs::read(&events_path).expect("event prefix reads");
        let exact_checkpoint = checkpoint.clone();
        let mut resumed = open_event_recovery(&workspace);
        replay_prefix(&mut resumed, &prefix);
        let attempted_checkpoint = match case {
            "missing" => None,
            "mismatched" => Some(ContextManifestCheckpoint {
                manifest: ContextManifest {
                    line: "{\"checkpoint\":2}\n".to_owned(),
                },
                ..checkpoint
            }),
            "wrong-event" => {
                event.event_type = EventType::MessageDelta;
                event.payload = serde_json::json!({
                    "content_delta": "again",
                    "message_id": "message-1",
                    "role": "assistant",
                });
                Some(checkpoint)
            }
            "extra-context" => Some(checkpoint),
            _ => unreachable!("closed recovery case matrix"),
        };
        let canonical = event.canonical_jsonl().expect("attempt canonicalizes");

        resumed
            .commit(&event, &canonical, attempted_checkpoint)
            .expect_err("non-exact context/event pair fails closed");
        assert_eq!(
            fs::read(&events_path).expect("event stream reads after rejection"),
            events_before,
            "case {case} must not append"
        );
        if case == "mismatched" {
            let exact_event = message_completed_event();
            let exact_canonical = exact_event
                .canonical_jsonl()
                .expect("exact retry canonicalizes");
            resumed
                .commit(&exact_event, &exact_canonical, Some(exact_checkpoint))
                .expect_err("a recovery error permanently closes the writer");
            resumed
                .reserve_productive_dispatch(ProductiveDispatchReservation::default())
                .expect_err("a recovery error permanently closes productive reservation");
            assert_eq!(
                fs::read(&events_path).expect("event stream reads after exact retry"),
                events_before,
                "an exact retry after recovery failure must not append"
            );
            resumed
                .finish()
                .expect_err("failed recovery writer reports poison after cleanup");
        }
    }
}

#[test]
fn conversation_progress_batch_keeps_its_durable_prefix_when_the_segment_limit_is_reached() {
    let workspace = empty_workspace("conversation-progress-partial-batch");
    create_review_run(&workspace);
    let run = review_run_dir(&workspace, "review-1");
    let writer_events = message_prefix_events();
    let [(first, first_canonical), (second, second_canonical)] = message_delta_batch();
    let prefix_bytes = writer_events
        .iter()
        .map(|event| {
            event
                .canonical_jsonl()
                .expect("prefix event canonicalizes")
                .len()
        })
        .sum::<usize>();
    fs::write(run.join("events.jsonl"), b"{}\n").expect("base segment becomes nonempty");
    fill_event_segments_after_base(
        &run,
        MAX_CONVERSATION_SEGMENT_BYTES
            - u64::try_from(prefix_bytes + first_canonical.len()).expect("event lengths fit u64"),
    );
    let (notifier, receiver) = live_event_channel();
    let mut writer = ConversationEventWriter::open_with_notifier(
        &workspace,
        "review",
        "review-1",
        false,
        Some(notifier),
    )
    .expect("conversation writer opens");
    for event in writer_events {
        let canonical = event.canonical_jsonl().expect("prefix event canonicalizes");
        writer
            .commit(&event, &canonical, None)
            .expect("prefix event commits");
        receiver
            .recv_timeout(Duration::from_millis(500))
            .expect("prefix notification arrives");
    }

    writer
        .commit(&first, &first_canonical, None)
        .expect("first delta enqueues");
    writer
        .commit(&second, &second_canonical, None)
        .expect("second delta enqueues");
    let error = writer
        .finish()
        .expect_err("the suffix cannot create a twenty-third segment");
    assert!(
        error.to_string().contains("segment count exceeds max"),
        "unexpected partial-batch error: {error}"
    );
    assert_eq!(
        receiver
            .recv_timeout(Duration::from_millis(500))
            .expect("durable prefix notification arrives")
            .highest_committed_sequence,
        first.sequence
    );
    assert!(
        receiver.recv_timeout(Duration::from_millis(50)).is_err(),
        "the rejected suffix must not notify"
    );

    let final_segment = run.join(format!(
        "events.{:06}.jsonl",
        crate::runtime::types::EVENT_STREAM_LIMITS.max_segments
    ));
    let mut file = OpenOptions::new()
        .read(true)
        .open(final_segment)
        .expect("final event segment opens");
    file.seek(SeekFrom::End(
        -i64::try_from(first_canonical.len()).expect("event length fits i64"),
    ))
    .expect("durable prefix seeks");
    let mut durable_suffix = vec![0; first_canonical.len()];
    file.read_exact(&mut durable_suffix)
        .expect("durable prefix reads");
    assert_eq!(durable_suffix, first_canonical.as_bytes());
}
