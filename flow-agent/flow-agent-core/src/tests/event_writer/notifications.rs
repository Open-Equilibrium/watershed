use super::super::test_support::workspace_copy;
use crate::runtime::{live_events::live_event_channel, session::run_flow_with_live_events};
use std::fs;

#[test]
fn disconnected_receiver_cannot_fail_persistence() {
    let workspace = workspace_copy("smoke-flow");
    let (disconnected, receiver) = live_event_channel();
    drop(receiver);
    let output = run_flow_with_live_events(&workspace, "smoke-flow", disconnected)
        .expect("receiver disconnect cannot fail persistence");
    assert_eq!(
        fs::read_to_string(&output.session_path)
            .expect("session log reads")
            .lines()
            .count(),
        output.event_count
    );
}
