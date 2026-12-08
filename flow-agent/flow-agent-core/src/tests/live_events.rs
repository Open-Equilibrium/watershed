use crate::runtime::live_events::LiveEventReceiveError;

#[test]
fn live_notification_receive_errors_have_stable_operator_diagnostics() {
    for (error, expected) in [
        (
            LiveEventReceiveError::Timeout,
            "live-event notification timed out",
        ),
        (
            LiveEventReceiveError::Closed,
            "live-event notification channel is closed",
        ),
    ] {
        assert_eq!(error.to_string(), expected);
    }
}
