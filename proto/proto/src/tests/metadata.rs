use crate::{EventEnvelope, EventType, parse_rfc3339_utc_timestamp};
use serde_json::json;

#[test]
fn envelope_metadata_validation_reports_invalid_fields() {
    let valid = EventEnvelope::new(
        "evt-001",
        EventType::SessionStarted,
        "session001",
        1,
        "2026-01-01T00:00:00Z",
        "flow-agent-cli",
        json!({}),
    );
    assert_eq!(valid.validate_metadata(), Ok(()));

    macro_rules! assert_invalid {
        ($field:ident, $value:expr) => {{
            let mut event = valid.clone();
            event.$field = $value;
            assert_eq!(
                event
                    .validate_metadata()
                    .expect_err(stringify!($field))
                    .field(),
                stringify!($field)
            );
        }};
    }
    assert_invalid!(sequence, 0);
    assert_invalid!(session_id, "Bad".to_owned());
    assert_invalid!(event_id, String::new());
    assert_invalid!(source, String::new());
    assert_invalid!(timestamp, "not-a-time".to_owned());
    assert_invalid!(correlation_id, Some(String::new()));
    assert_invalid!(flow_id, Some(String::new()));
    assert_invalid!(parent_flow_id, Some(String::new()));
}

#[test]
fn timestamp_parser_accepts_only_the_canonical_utc_z_form() {
    assert!(parse_rfc3339_utc_timestamp("2026-02-28T23:59:59Z").is_some());
    assert!(parse_rfc3339_utc_timestamp("2028-02-29T00:00:00.123Z").is_some());
    for value in [
        "2026-01-01T00:00:00+00:00",
        "2026-01-01 00:00:00Z",
        "2026-13-01T00:00:00Z",
        "2026-00-01T00:00:00Z",
        "2026-02-29T00:00:00Z",
        "2026-04-31T00:00:00Z",
        "2026-01-01T24:00:00Z",
        "2026-01-01T00:60:00Z",
        "2026-01-01T00:00:60Z",
        "2026-01-01T00:00:00.Z",
        "2026-01-01T00:00:00.badZ",
        "20260101T00:00:00Z",
    ] {
        assert!(parse_rfc3339_utc_timestamp(value).is_none(), "{value}");
    }
}
