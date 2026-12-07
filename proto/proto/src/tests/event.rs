mod payload;

use super::{raw_event, test_event};

use crate::{CanonicalJsonError, EventEnvelope};

use serde_json::{Value, json};

fn assert_rejected_everywhere(event: &EventEnvelope, raw: Value, needle: &str) {
    for err in [
        event
            .canonical_jsonl()
            .expect_err("canonical serialization must reject the event")
            .to_string(),
        serde_json::to_string(event)
            .expect_err("ordinary serialization must reject the event")
            .to_string(),
        serde_json::from_value::<EventEnvelope>(raw)
            .expect_err("deserialization must reject the event")
            .to_string(),
    ] {
        assert!(err.contains(needle), "{err}");
    }
}

#[test]
fn event_payload_must_be_a_json_object_at_every_entry_point() {
    let event = test_event(Value::Null);

    let err = event
        .canonical_jsonl()
        .expect_err("non-object payload must fail");
    assert!(matches!(err, CanonicalJsonError::NonObjectPayload));
    assert_eq!(err.to_string(), "event payload must be a JSON object");

    let mut raw = raw_event(json!({}));
    raw["payload"] = Value::Null;
    assert_rejected_everywhere(&event, raw, "payload must be a JSON object");
}

#[test]
fn unsupported_protocol_version_is_rejected_at_every_entry_point() {
    let mut event = test_event(json!({"reason": "fixture-start"}));
    event.protocol_version = "1".to_owned();

    let err = event
        .canonical_jsonl()
        .expect_err("unsupported protocol version must fail");
    assert!(matches!(
        err,
        CanonicalJsonError::UnsupportedProtocolVersion { .. }
    ));
    assert_eq!(
        err.to_string(),
        "unsupported protocol_version \"1\"; expected \"0\""
    );

    let mut raw = raw_event(json!({"reason": "fixture-start"}));
    raw["protocol_version"] = json!("1");
    assert_rejected_everywhere(&event, raw, "unsupported protocol_version");
}

#[test]
fn event_envelope_rejects_additional_fields_with_reserved_names() {
    for field in ["event_id", "flow_id"] {
        let mut event = test_event(json!({"reason": "fixture-start"}));
        event
            .additional_fields
            .insert(field.to_owned(), json!("unexpected"));

        let err = serde_json::to_string(&event).expect_err("reserved field must fail");
        assert!(err.to_string().contains(field));
        let err = event
            .canonical_jsonl()
            .expect_err("reserved field must fail canonical serialization");
        assert!(err.to_string().contains(field));
    }
}

#[test]
fn event_validation_rejects_nfc_colliding_payload_keys() {
    let colliding = json!({"\u{e9}": true, "e\u{301}": false});
    for (payload, location) in [
        (colliding.clone(), "payload."),
        (json!({"future": colliding}), "payload.future."),
    ] {
        let event = test_event(payload.clone());
        let error = event
            .validate_v0()
            .expect_err("NFC-colliding keys must be rejected by validation");
        assert!(error.field().starts_with(location), "{error}");
        assert_eq!(
            error.requirement(),
            "must not repeat after NFC normalization"
        );

        let wire = json!({
            "event_id": "evt-001",
            "event_type": "session.started",
            "payload": payload,
            "protocol_version": "0",
            "sequence": 1,
            "session_id": "smoke001",
            "source": "flow-agent-cli",
            "timestamp": "2026-01-01T00:00:00Z"
        });
        serde_json::from_value::<EventEnvelope>(wire)
            .expect_err("NFC-colliding keys must be rejected by deserialization");
    }
}
