use super::super::helpers::{
    create_directory_alias, empty_workspace, remove_directory_alias, workspace_session_dir,
};
use super::{
    create_review_run, file_tree_bytes, open_notified_review_writer,
    recovery_fixtures::{
        fill_event_segments_after_base, message_delta_batch, message_prefix_events,
        review_session_started_event,
    },
};
use crate::runtime::{
    context::ContextObject,
    conversations::{
        ConversationEventWriter, MAX_CONVERSATION_RECORD_BYTES, RunObjectStore,
        set_conversation_file_sync_error_for_path_for_test,
        set_conversation_out_of_band_append_before_next_append_for_path_for_test,
    },
    digest::sha256_hex,
    event_writer::RuntimeEventSink,
    fs_guards::{PowerLoss, apply_power_loss, finish_durable_trace, start_power_loss_trace},
    productive_capacity::ProductiveDispatchReservation,
    session_reading::SessionEventReader,
    types::{
        CONTEXT_MANIFEST_STREAM_LIMITS, EVENT_STREAM_LIMITS, MAX_SESSION_OBJECTS,
        MAX_SESSION_SEGMENT_BYTES,
    },
};
use proto::{EventEnvelope, EventType};
use std::{
    fs,
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::Duration,
};

fn review_run(workspace: &Path) -> PathBuf {
    workspace_session_dir(workspace).join("review/runs/review-1")
}

fn open_review_writer(workspace: &Path) -> ConversationEventWriter {
    ConversationEventWriter::open(workspace, "review", "review-1", false)
        .expect("conversation writer opens")
}

fn started_event(event_id: &str) -> EventEnvelope {
    EventEnvelope::new(
        event_id,
        EventType::SessionStarted,
        "review-1",
        1,
        "2026-08-16T12:00:00Z",
        "flow-agent-cli",
        serde_json::json!({}),
    )
}

#[test]
fn conversation_writer_reservation_stays_bound_to_its_open_run() {
    let original = empty_workspace("conversation-writer-bound-run-original");
    let replacement = empty_workspace("conversation-writer-bound-run-replacement");
    create_review_run(&original);
    create_review_run(&replacement);
    let replacement_run = review_run(&replacement);
    fs::remove_file(replacement_run.join("events.jsonl"))
        .expect("replacement event stream is removed");
    let replacement_before = file_tree_bytes(&replacement_run);

    let alias = empty_workspace("conversation-writer-bound-run-alias");
    fs::remove_dir(&*alias).expect("workspace alias starts absent");
    create_directory_alias(&alias, &original);
    let mut writer = open_review_writer(&alias);

    remove_directory_alias(&alias);
    create_directory_alias(&alias, &replacement);

    writer
        .reserve_productive_dispatch(ProductiveDispatchReservation::default())
        .expect("reservation uses the run retained when the writer opened");
    assert_eq!(
        file_tree_bytes(&replacement_run),
        replacement_before,
        "the replacement run remains untouched"
    );

    remove_directory_alias(&alias);
    fs::create_dir(&*alias).expect("workspace alias cleanup root is restored");
}

#[test]
fn conversation_writer_rejects_a_replaced_event_stream_without_mutating_its_target() {
    let workspace = empty_workspace("conversation-writer-replaced-event-stream");
    create_review_run(&workspace);
    let mut writer = open_review_writer(&workspace);
    let events = review_run(&workspace).join("events.jsonl");
    let outside = workspace.join("outside-events.jsonl");
    let outside_before = b"outside target\n";
    fs::write(&outside, outside_before).expect("outside target writes");
    fs::remove_file(&events).expect("validated event stream is removed");
    fs::hard_link(&outside, &events).expect("event stream is replaced by an outside hard link");

    let event = started_event("evt-001");
    let canonical = event.canonical_jsonl().expect("event canonicalizes");
    writer
        .commit(&event, &canonical, None)
        .expect_err("a replaced event stream fails closed");
    assert_eq!(
        fs::read(&outside).expect("outside target reads"),
        outside_before
    );
}

#[test]
fn conversation_writer_rejects_an_out_of_band_append_between_commits() {
    let workspace = empty_workspace("conversation-writer-out-of-band-append");
    create_review_run(&workspace);
    let events_path = review_run(&workspace).join("events.jsonl");
    let mut writer = open_review_writer(&workspace);
    let [first, second, _] = message_prefix_events();
    let first_canonical = first.canonical_jsonl().expect("first event canonicalizes");
    writer
        .commit(&first, &first_canonical, None)
        .expect("first event commits");

    let second_canonical = second
        .canonical_jsonl()
        .expect("second event canonicalizes");
    set_conversation_out_of_band_append_before_next_append_for_path_for_test(
        &events_path,
        second_canonical.as_bytes().to_vec(),
    );

    writer
        .commit(&second, &second_canonical, None)
        .expect_err("an out-of-band append fails closed");
    assert_eq!(
        fs::read_to_string(&events_path).expect("event stream reads after rejection"),
        format!("{first_canonical}{second_canonical}"),
        "the rejected commit must not add a duplicate event"
    );
}

#[test]
fn shutdown_syncs_events_even_when_context_sync_fails() {
    let workspace = empty_workspace("conversation-writer-context-sync-failure");
    create_review_run(&workspace);
    let session = workspace_session_dir(&workspace);
    let run = review_run(&workspace);
    let mut writer = open_review_writer(&workspace);
    start_power_loss_trace(&session, None);
    for event in message_prefix_events() {
        let canonical = event.canonical_jsonl().expect("prefix event canonicalizes");
        writer
            .commit(&event, &canonical, None)
            .expect("prefix event commits");
    }
    let [(first, first_canonical), (second, second_canonical)] = message_delta_batch();
    writer
        .commit(&first, &first_canonical, None)
        .expect("first delta enqueues");
    writer
        .commit(&second, &second_canonical, None)
        .expect("second delta enqueues");
    set_conversation_file_sync_error_for_path_for_test(
        &run.join("contexts.jsonl"),
        io::ErrorKind::Other,
    );

    let error = writer
        .finish()
        .expect_err("the context sync failure remains visible");
    assert!(
        error
            .to_string()
            .contains("injected conversation file synchronization failure"),
        "{error}"
    );
    apply_power_loss(&session, PowerLoss::Drop);
    finish_durable_trace(&session);
    let events = fs::read_to_string(run.join("events.jsonl")).expect("events stream reads");
    assert!(
        events.ends_with(&format!("{first_canonical}{second_canonical}")),
        "acknowledged events survive a power loss after shutdown"
    );
}

#[test]
fn conversation_writer_reservation_accepts_exact_event_capacity_and_rejects_one_beyond() {
    let workspace = empty_workspace("conversation-productive-reservation-limit");
    create_review_run(&workspace);
    let run = review_run(&workspace);
    let events = run.join("events.jsonl");
    let mut events = fs::OpenOptions::new()
        .write(true)
        .open(&events)
        .expect("base event segment opens");
    events
        .set_len(MAX_SESSION_SEGMENT_BYTES)
        .expect("base event segment fills");
    events
        .seek(SeekFrom::End(-1))
        .expect("base event segment end seeks");
    events
        .write_all(b"\n")
        .expect("base event segment stays record-terminated");
    fill_event_segments_after_base(&run, MAX_SESSION_SEGMENT_BYTES - 1);
    let mut writer = open_review_writer(&workspace);
    let one_event_byte = ProductiveDispatchReservation {
        event_bytes: 1,
        ..ProductiveDispatchReservation::default()
    };
    writer
        .reserve_productive_dispatch(one_event_byte)
        .expect("exact event capacity is reserved");

    let mut last_segment = fs::OpenOptions::new()
        .write(true)
        .open(run.join(format!(
            "events.{:06}.jsonl",
            EVENT_STREAM_LIMITS.max_segments
        )))
        .expect("last event segment opens");
    last_segment
        .seek(SeekFrom::End(-1))
        .expect("last event segment end seeks");
    last_segment
        .write_all(b"x\n")
        .expect("last event segment grows one terminated byte");
    writer
        .reserve_productive_dispatch(one_event_byte)
        .expect_err("one byte beyond event capacity is rejected");
}

#[test]
fn productive_reservation_reuses_shared_object_usage_for_live_and_recovery_writers() {
    let workspace = empty_workspace("conversation-productive-reservation-object-snapshot");
    create_review_run(&workspace);
    let run_objects =
        RunObjectStore::open(&workspace, "review", "review-1").expect("object store opens");
    let object = ContextObject {
        digest: sha256_hex(b"shared productive object"),
        bytes: b"shared productive object".to_vec(),
    };
    run_objects
        .persist(std::slice::from_ref(&object))
        .expect("shared object store is populated");

    let mut live = ConversationEventWriter::open_with_run_objects(
        &workspace,
        "review",
        "review-1",
        false,
        None,
        run_objects.clone(),
    )
    .expect("live writer opens over the shared object store");
    live.reserve_productive_dispatch(ProductiveDispatchReservation::default())
        .expect("live reservation succeeds");
    live.reserve_productive_dispatch(ProductiveDispatchReservation {
        object_count: MAX_SESSION_OBJECTS,
        ..ProductiveDispatchReservation::default()
    })
    .expect_err("an over-capacity object reservation is rejected");
    live.reserve_productive_dispatch(ProductiveDispatchReservation::default())
        .expect("a capacity rejection remains retryable");

    let mut recovery = ConversationEventWriter::open_for_recovery_with_run_objects(
        &workspace,
        "review",
        "review-1",
        false,
        None,
        run_objects,
    )
    .expect("recovery writer opens over the shared object store");
    recovery
        .reserve_productive_dispatch(ProductiveDispatchReservation::default())
        .expect("recovery writer with an empty prefix enters the live path");
}

#[test]
fn productive_reservation_rejects_a_failed_shared_object_store() {
    let workspace = empty_workspace("conversation-productive-reservation-object-failure");
    create_review_run(&workspace);
    let expected = ContextObject {
        digest: sha256_hex(b"safe"),
        bytes: b"safe".to_vec(),
    };
    fs::write(
        review_run(&workspace)
            .join("objects")
            .join(&expected.digest),
        b"evil",
    )
    .expect("mismatched existing object fixture writes");
    let run_objects =
        RunObjectStore::open(&workspace, "review", "review-1").expect("object store opens");
    let mut writer = ConversationEventWriter::open_with_run_objects(
        &workspace,
        "review",
        "review-1",
        false,
        None,
        run_objects.clone(),
    )
    .expect("writer opens over the shared object store");

    run_objects
        .persist(std::slice::from_ref(&expected))
        .expect_err("unsafe existing object poisons the shared store");
    let error = writer
        .reserve_productive_dispatch(ProductiveDispatchReservation::default())
        .expect_err("reservation rejects a failed shared store");

    assert!(
        error
            .to_string()
            .contains("run object store is closed after a prior failure")
    );
}

#[test]
fn conversation_writer_reservation_rejects_record_boundary_segment_exhaustion() {
    let workspace = empty_workspace("conversation-productive-reservation-segments");
    create_review_run(&workspace);
    let run = review_run(&workspace);
    for stem in ["events", "contexts"] {
        let limits = if stem == "events" {
            EVENT_STREAM_LIMITS
        } else {
            CONTEXT_MANIFEST_STREAM_LIMITS
        };
        for ordinal in 1..=limits.max_segments {
            let path = if ordinal == 1 {
                run.join(format!("{stem}.jsonl"))
            } else {
                run.join(format!("{stem}.{ordinal:06}.jsonl"))
            };
            let file = fs::OpenOptions::new()
                .write(true)
                .create(ordinal != 1)
                .open(path)
                .expect("stream segment opens");
            let bytes = if ordinal == limits.max_segments {
                MAX_SESSION_SEGMENT_BYTES
            } else {
                1
            };
            file.set_len(bytes).expect("stream segment fills");
        }
    }
    let mut writer = open_review_writer(&workspace);

    writer
        .reserve_productive_dispatch(ProductiveDispatchReservation {
            event_bytes: u64::try_from(MAX_CONVERSATION_RECORD_BYTES + 1).unwrap(),
            event_count: 1,
            event_record_bytes: u64::try_from(MAX_CONVERSATION_RECORD_BYTES + 1).unwrap(),
            ..ProductiveDispatchReservation::default()
        })
        .expect_err("event reservation cannot rotate beyond the last segment");
    writer
        .reserve_productive_dispatch(ProductiveDispatchReservation {
            context_bytes: 1,
            ..ProductiveDispatchReservation::default()
        })
        .expect_err("context reservation cannot rotate beyond the last segment");
}

#[test]
fn conversation_live_notification_locates_its_exact_nested_run() {
    let workspace = empty_workspace("conversation-live-notification-locator");
    let event = review_session_started_event();
    let canonical = event.canonical_jsonl().expect("event canonicalizes");
    let (mut writer, receiver) = open_notified_review_writer(&workspace);
    writer
        .commit(&event, &canonical, None)
        .expect("event commits");
    writer.finish().expect("conversation writer finishes");
    drop(writer);

    let notification = receiver
        .recv_timeout(Duration::from_millis(50))
        .expect("nested run notification arrives");
    assert_eq!(notification.conversation_id.as_deref(), Some("review"));
    assert_eq!(notification.session_id, "review-1");
    let mut reader = SessionEventReader::open_conversation_run(
        &workspace,
        notification
            .conversation_id
            .as_deref()
            .expect("nested notification owns a conversation locator"),
        &notification.session_id,
    )
    .expect("notification locator opens its nested run");
    assert_eq!(
        reader.read_after(0).expect("nested events read"),
        vec![event]
    );
}
