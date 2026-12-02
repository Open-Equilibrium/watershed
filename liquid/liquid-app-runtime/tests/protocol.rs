mod common;

use common::{call, error_of, exchange, files, frame, load, run};
use liquid_app_runtime::MAX_WORKER_REQUEST_BYTES;
use serde_json::json;

#[test]
fn a_malformed_request_is_refused_and_the_session_goes_on() {
    let app = files(&[(
        "app.ts",
        "export function one(): number {\n  return 1;\n}\n",
    )]);
    let mut input = frame(b"{not json");
    input.extend(frame(
        &serde_json::to_vec(&load("app.ts", &app)).expect("serializes"),
    ));
    input.extend(frame(
        &serde_json::to_vec(&call("one", json!([]))).expect("serializes"),
    ));
    let (responses, result) = run(input);
    assert!(result.is_ok());
    assert_eq!(error_of(&responses[0]).0, "worker");
    assert_eq!(responses[1]["status"], "loaded");
    assert_eq!(responses[2], json!({"status": "value", "value": 1}));
}

#[test]
fn a_call_before_any_load_is_refused() {
    let responses = exchange(&[call("one", json!([]))]);
    let (kind, message) = error_of(&responses[0]);
    assert_eq!(kind, "worker");
    assert_eq!(message, "no App is loaded");
}

#[test]
fn an_oversize_request_frame_is_refused_and_ends_the_session() {
    let header = ((MAX_WORKER_REQUEST_BYTES + 1) as u32).to_be_bytes();
    let (responses, result) = run(header.to_vec());
    assert!(result.is_err());
    let (kind, message) = error_of(&responses[0]);
    assert_eq!(kind, "limit");
    assert!(
        message.contains(&MAX_WORKER_REQUEST_BYTES.to_string()),
        "{message}"
    );
}
