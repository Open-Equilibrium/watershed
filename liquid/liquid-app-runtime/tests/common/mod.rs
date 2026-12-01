#![allow(dead_code)]

use liquid_app_runtime::serve;
use serde_json::{Value, json};
use std::{collections::BTreeMap, io::Cursor};

pub fn files(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(name, source)| (name.to_string(), source.to_string()))
        .collect()
}

pub fn load(entry: &str, files: &BTreeMap<String, String>) -> Value {
    json!({"op": "load", "entry": entry, "files": files})
}

pub fn call(export: &str, args: Value) -> Value {
    json!({"op": "call", "export": export, "args": args})
}

pub fn frame(payload: &[u8]) -> Vec<u8> {
    let mut bytes = (payload.len() as u32).to_be_bytes().to_vec();
    bytes.extend_from_slice(payload);
    bytes
}

pub fn exchange(requests: &[Value]) -> Vec<Value> {
    let input: Vec<u8> = requests
        .iter()
        .flat_map(|request| frame(&serde_json::to_vec(request).expect("request serializes")))
        .collect();
    run(input).0
}

pub fn run(input: Vec<u8>) -> (Vec<Value>, std::io::Result<()>) {
    let mut output = Vec::new();
    let result = serve(Cursor::new(input), &mut output);
    let mut responses = Vec::new();
    let mut rest = output.as_slice();
    while !rest.is_empty() {
        let len = u32::from_be_bytes(rest[..4].try_into().expect("four bytes")) as usize;
        responses.push(serde_json::from_slice(&rest[4..4 + len]).expect("response is JSON"));
        rest = &rest[4 + len..];
    }
    (responses, result)
}

pub fn error_of(response: &Value) -> (&str, &str) {
    assert_eq!(
        response["status"], "error",
        "expected an error, got {response}"
    );
    (
        response["kind"].as_str().expect("error kind"),
        response["message"].as_str().expect("error message"),
    )
}
