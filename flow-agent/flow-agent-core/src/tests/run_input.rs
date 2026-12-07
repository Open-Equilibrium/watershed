use crate::runtime::{
    run_input::{MAX_FLOW_RUN_INPUT_BYTES, parse_flow_run_input},
    types::RuntimeError,
};

fn canonical_input(value: serde_json::Value) -> String {
    proto::canonical_json(&serde_json::json!({
        "schema": "flow-run-input-v0",
        "value": value,
    }))
    .expect("input canonicalizes")
}

#[test]
fn run_input_rejects_noncanonical_duplicate_unknown_and_oversized_sources() {
    let canonical = canonical_input(serde_json::json!({"type":"boolean","value":true}));
    assert!(parse_flow_run_input(&canonical).is_ok());

    for source in [
        r#"{ "schema":"flow-run-input-v0","value":{"type":"boolean","value":true}}"#,
        r#"{"schema":"flow-run-input-v0","schema":"flow-run-input-v0","value":{"type":"boolean","value":true}}"#,
        r#"{"extra":true,"schema":"flow-run-input-v0","value":{"type":"boolean","value":true}}"#,
        r#"{"schema":"flow-run-input-v0","value":{"extra":true,"type":"boolean","value":true}}"#,
        r#"{"schema":"other","value":{"type":"boolean","value":true}}"#,
        r#"{"schema":"flow-run-input-v0","value":{"type":"map","value":{"x":{"type":"string","value":"a"},"x":{"type":"string","value":"b"}}}}"#,
    ] {
        assert!(
            matches!(parse_flow_run_input(source), Err(RuntimeError::Usage(_))),
            "source unexpectedly accepted: {source}"
        );
    }

    let oversized = "x".repeat(MAX_FLOW_RUN_INPUT_BYTES + 1);
    assert!(matches!(
        parse_flow_run_input(&oversized),
        Err(RuntimeError::Usage(message)) if message.contains("exceeds max")
    ));
}

fn typed_container(kind: &str, entries: usize) -> String {
    let value = serde_json::json!({"type": "boolean", "value": true});
    let payload = if kind == "list" {
        serde_json::Value::Array(vec![value; entries])
    } else {
        serde_json::Value::Object(
            (0..entries)
                .map(|index| (format!("key-{index:04}"), value.clone()))
                .collect(),
        )
    };
    canonical_input(serde_json::json!({"type": kind, "value": payload}))
}

#[test]
fn run_input_enforces_the_protocol_value_count_limit() {
    for kind in ["list", "map"] {
        parse_flow_run_input(&typed_container(kind, 1_023))
            .unwrap_or_else(|error| panic!("{kind}: 1,024 values are accepted: {error}"));

        let error = parse_flow_run_input(&typed_container(kind, 1_024))
            .expect_err("1,025 values are rejected");
        assert!(error.to_string().contains("1024 values"), "{kind}: {error}");
    }
}
