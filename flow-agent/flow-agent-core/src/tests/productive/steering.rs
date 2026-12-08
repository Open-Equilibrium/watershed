use super::super::support::run_isolated_test;
use crate::runtime::{steering::take_productive_steering, types::RuntimeError};
use std::{thread, time::Duration};

#[test]
fn an_interrupt_ends_a_paused_wait_as_cancellation() {
    if run_isolated_test("WATERSHED_STEERING_PAUSE_INTERRUPT_CHILD") {
        return;
    }
    crate::begin_productive_operation().expect("productive operation begins");
    crate::request_productive_pause();
    let waiter = thread::spawn(take_productive_steering);
    thread::sleep(Duration::from_millis(50));

    crate::request_productive_interrupt();

    assert!(matches!(
        waiter.join().unwrap(),
        Err(RuntimeError::Cancelled)
    ));
    crate::settle_productive_operation();
}

#[test]
fn the_steering_queue_holds_a_bounded_number_of_messages() {
    if run_isolated_test("WATERSHED_STEERING_QUEUE_BOUND_CHILD") {
        return;
    }
    for index in 0..crate::MAX_PENDING_STEERING_MESSAGES {
        crate::steer_productive_run(format!("message {index}")).expect("the queue has room");
    }
    crate::request_productive_pause();

    assert!(crate::steer_productive_run("one more".to_owned()).is_err());
    let waiting = crate::drain_productive_steering();
    assert_eq!(waiting.len(), crate::MAX_PENDING_STEERING_MESSAGES);
    assert_eq!(waiting.last().map(String::as_str), Some("message 15"));
    crate::steer_productive_run("room again".to_owned()).expect("draining frees the queue");
}
