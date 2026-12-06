use super::super::super::helpers::empty_workspace;
use super::super::create_review_run;
use super::super::recovery_fixtures::{
    context_checkpoint, context_checkpoint_with_exact_canonical_bytes,
    context_only_recovery_fixture, fill_event_segments_after_base, message_completed_event,
    message_delta_batch, message_delta_event, message_prefix_events,
    second_message_completed_event, second_message_delta_event,
};
use super::{open_event_recovery, review_run_dir};
use crate::runtime::{
    context::{ContextManifest, ContextManifestCheckpoint},
    conversations::{ConversationEventWriter, MAX_CONVERSATION_SEGMENT_BYTES},
    event_writer::RuntimeEventSink,
    live_events::live_event_channel,
    productive_capacity::ProductiveDispatchReservation,
    segmented_appender::{
        reset_session_stream_parent_sync_count_for_test, session_stream_parent_sync_count_for_test,
        set_session_stream_parent_sync_error_for_test,
    },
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
fn rotated_context_checkpoint_retry_resyncs_segment_parent_before_success() {
    let workspace = empty_workspace("conversation-rotated-context-parent-sync-retry");
    create_review_run(&workspace);
    let run = review_run_dir(&workspace, "review-1");
    let events_path = run.join("events.jsonl");
    let contexts_path = run.join("contexts.jsonl");
    let rotated_path = run.join("contexts.000002.jsonl");
    let prior_checkpoint = context_checkpoint_with_exact_canonical_bytes(
        usize::try_from(MAX_CONVERSATION_SEGMENT_BYTES).expect("segment size fits usize"),
    );
    let mut prefix = message_prefix_events().to_vec();
    prefix.push(message_delta_event());
    prefix.push(message_completed_event());
    prefix.push(second_message_delta_event());
    let prefix_bytes = prefix
        .iter()
        .map(|event| event.canonical_jsonl().expect("prefix event canonicalizes"))
        .collect::<String>();
    fs::write(&events_path, &prefix_bytes).expect("event prefix writes");
    fs::write(&contexts_path, &prior_checkpoint.manifest.line).expect("full context prefix writes");

    let target = second_message_completed_event();
    let canonical = target.canonical_jsonl().expect("checkpoint canonicalizes");
    let target_checkpoint = context_checkpoint();
    let replay_context_prefix = |writer: &mut ConversationEventWriter| {
        for event in &prefix {
            let line = event.canonical_jsonl().expect("prefix event canonicalizes");
            let checkpoint =
                (event.event_type == EventType::MessageCompleted).then(|| prior_checkpoint.clone());
            writer
                .commit(event, &line, checkpoint)
                .expect("event/context prefix replays");
        }
    };
    let mut writer = open_event_recovery(&workspace);
    replay_context_prefix(&mut writer);
    set_session_stream_parent_sync_error_for_test(&run, io::ErrorKind::Other);
    writer
        .commit(&target, &canonical, Some(target_checkpoint.clone()))
        .expect_err("rotated context parent-sync failure is reported");
    assert_eq!(
        fs::read(&rotated_path).expect("empty rotated context segment reads"),
        b""
    );
    assert_eq!(
        fs::read(&events_path).expect("event prefix reads after failure"),
        prefix_bytes.as_bytes(),
        "message.completed must not append before its context segment is anchored"
    );
    drop(writer);

    let (notifier, receiver) = live_event_channel();
    let mut recovered = ConversationEventWriter::open_for_recovery(
        &workspace,
        "review",
        "review-1",
        false,
        Some(notifier),
    )
    .expect("rotated context recovery writer opens");
    replay_context_prefix(&mut recovered);
    reset_session_stream_parent_sync_count_for_test(&run);
    recovered
        .commit(&target, &canonical, Some(target_checkpoint.clone()))
        .expect("exact context checkpoint retry succeeds");
    assert!(
        session_stream_parent_sync_count_for_test(&run) > 0,
        "retry succeeded without synchronizing the rotated context parent"
    );
    receiver
        .recv_timeout(Duration::from_millis(500))
        .expect("message.completed notification follows durable retry");
    recovered.finish().expect("recovered writer finishes");
    assert_eq!(
        fs::read(&contexts_path).expect("base context segment reads"),
        prior_checkpoint.manifest.line.as_bytes()
    );
    let rotated = fs::read_to_string(&rotated_path).expect("rotated context segment reads");
    assert_eq!(rotated, target_checkpoint.manifest.line);
    assert_eq!(
        fs::read_to_string(&events_path)
            .expect("event stream reads")
            .matches(&canonical)
            .count(),
        1
    );
}

#[test]
fn exact_recovery_appends_the_event_missing_after_its_durable_context() {
    let (workspace, prefix, event, checkpoint) =
        context_only_recovery_fixture("conversation-context-only-recovery", false);
    let run = review_run_dir(&workspace, "review-1");
    let contexts_before =
        fs::read(run.join("contexts.jsonl")).expect("durable context prefix reads");
    let (notifier, receiver) = live_event_channel();
    let mut resumed = ConversationEventWriter::open_for_recovery(
        &workspace,
        "review",
        "review-1",
        true,
        Some(notifier),
    )
    .expect("recovery writer opens");
    replay_prefix(&mut resumed, &prefix);

    let canonical = event.canonical_jsonl().expect("completion canonicalizes");
    resumed
        .commit(&event, &canonical, Some(checkpoint.clone()))
        .expect("missing event is repaired from the exact context checkpoint");
    resumed.finish().expect("recovery writer finishes");

    let events = fs::read_to_string(run.join("events.jsonl")).expect("event stream reads");
    assert!(events.ends_with(&canonical));
    assert_eq!(events.matches(&canonical).count(), 1);
    assert_eq!(
        fs::read(run.join("contexts.jsonl")).expect("context stream reads"),
        contexts_before
    );
    assert_eq!(resumed.event_count(), 5);
    assert_eq!(
        resumed.last_checkpoint(),
        Some((event.sequence, event.timestamp.as_str()))
    );
    assert_eq!(resumed.captured_jsonl(), Some(canonical.as_str()));
    let notification = receiver
        .recv_timeout(Duration::from_millis(50))
        .expect("repaired event notification arrives");
    assert_eq!(notification.first_committed_sequence, event.sequence);
    assert_eq!(notification.highest_committed_sequence, event.sequence);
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
