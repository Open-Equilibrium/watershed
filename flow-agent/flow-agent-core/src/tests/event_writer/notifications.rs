use super::support::{enqueue_test_event, progress_writer, reserved_session};
use crate::runtime::live_events::live_event_channel;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[test]
fn notification_is_observable_only_after_the_sequence_is_persisted() {
    let (_workspace, reservation) = reserved_session("event-writer-notify-order", "hello001");
    let (notifier, receiver) = live_event_channel();
    let receiver = Arc::new(Mutex::new(receiver));
    let (mut writer, _, event, appends) = progress_writer(
        &reservation,
        0,
        notifier,
        None,
        Some(Arc::clone(&receiver)),
        None,
    );
    let jsonl = enqueue_test_event(&mut writer, &event);
    writer.finish().expect("writer finishes");

    let notification = receiver
        .lock()
        .expect("notification probe lock")
        .recv_timeout(Duration::ZERO)
        .expect("successful append is notified");
    assert_eq!(notification.highest_committed_sequence, event.sequence);
    assert_eq!(
        appends.lock().expect("append probe lock").as_slice(),
        [jsonl.into_bytes()]
    );
    drop(writer);
    reservation.release_lock().expect("reservation rolls back");
}
