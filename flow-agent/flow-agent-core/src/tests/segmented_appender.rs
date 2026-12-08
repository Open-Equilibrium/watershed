use super::event_writer::support::{assert_error_contains, reserved_session};
use crate::runtime::{
    fs_guards::{AnchoredFile, set_directory_sync_error_for_test},
    segmented_appender::{EventLogAppender, SessionLogAppender},
    types::MAX_SESSION_SEGMENT_BYTES,
};
use std::{
    fs,
    io::{self},
};

fn write_full_base_segment(base: &AnchoredFile) {
    let mut full_segment =
        vec![b'x'; usize::try_from(MAX_SESSION_SEGMENT_BYTES).expect("segment size fits")];
    *full_segment.last_mut().expect("segment is nonempty") = b'\n';
    fs::write(base.diagnostic_path(), full_segment)
        .expect("base segment reaches the rotation boundary");
}

#[test]
fn event_appender_rejects_a_canonical_path_replaced_while_handle_remains_linked() {
    let (_workspace, reservation) = reserved_session("event-writer-relinked-handle", "relinked001");
    let path = reservation.session_path.diagnostic_path();
    let moved = path.with_extension("moved");
    let mut appender = SessionLogAppender::open(&reservation.session_path).expect("appender opens");
    fs::rename(path, &moved).expect("canonical segment moves while remaining linked");
    fs::write(path, b"replacement\n").expect("replacement segment writes");

    let err = appender
        .append(path, b"lost event\n")
        .expect_err("replaced canonical segment must fail closed");

    assert_error_contains(&err, "identity changed");
    assert_eq!(fs::read(&moved).expect("moved segment remains"), b"");
    assert_eq!(
        fs::read(path).expect("replacement segment remains"),
        b"replacement\n"
    );
    drop(appender);
    reservation.simulate_abrupt_termination();
}

#[cfg(target_os = "linux")]
#[test]
fn event_appender_fails_closed_on_inventory_drift_and_a_lost_watch() {
    use crate::runtime::fs_guards::segmented_jsonl_path;
    let (_workspace, reservation) =
        reserved_session("event-writer-inventory-drift", "inventorydrift001");
    let appender = SessionLogAppender::open(&reservation.session_path).expect("appender opens");
    let sibling = segmented_jsonl_path(&reservation.session_path, 2).expect("sibling path");
    fs::write(sibling.diagnostic_path(), b"\n").expect("unexpected sibling writes");
    let path = reservation.session_path.diagnostic_path();

    for check in 1..=2 {
        let error = appender
            .len(path)
            .expect_err("an unexpected sibling must fail every length check");
        assert!(
            error.to_string().contains("segment inventory changed"),
            "check {check}: {error}"
        );
    }
    appender.remove_inventory_watch_for_test();
    let error = appender
        .len(path)
        .expect_err("a lost watch fails the check that finds it");
    assert_error_contains(&error, "was invalidated");
    let error = appender
        .len(path)
        .expect_err("an unexpected sibling must keep failing after the watch is lost");
    assert_error_contains(&error, "segment inventory changed");
    drop(appender);
    reservation.release_lock().expect("reservation rolls back");
}

#[test]
fn rotated_segment_checkpoint_requires_directory_sync() {
    let (_workspace, reservation) =
        reserved_session("event-segment-directory-sync", "segmentsync001");
    write_full_base_segment(&reservation.session_path);
    let mut appender = SessionLogAppender::open(&reservation.session_path).expect("appender opens");
    appender
        .append(reservation.session_path.diagnostic_path(), b"next\n")
        .expect("the next segment is appended");
    set_directory_sync_error_for_test(io::ErrorKind::Other);

    let error = appender
        .sync(reservation.session_path.diagnostic_path())
        .expect_err("the semantic checkpoint requires namespace durability");

    assert!(
        error
            .to_string()
            .contains("injected directory synchronization failure"),
        "{error}"
    );
    appender
        .sync(reservation.session_path.diagnostic_path())
        .expect("the directory sync can be retried");
    drop(appender);
    reservation.release_lock().expect("reservation rolls back");
}
