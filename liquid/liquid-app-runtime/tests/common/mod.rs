#![allow(dead_code)]

use liquid_app_runtime::{AppWorker, Confinement, serve};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::Cursor,
    path::Path,
    sync::{Arc, Mutex},
};

pub fn confinement() -> Confinement {
    if cfg!(target_os = "macos") {
        Confinement::Seatbelt
    } else {
        Confinement::UnconfinedForTests
    }
}

pub fn spawn() -> AppWorker {
    AppWorker::spawn(
        Path::new(env!("CARGO_BIN_EXE_liquid-app-worker")),
        confinement(),
    )
    .expect("the worker starts")
}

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

pub fn answer(value: Value) -> Value {
    json!({"op": "answer", "value": value})
}

pub fn refusal(kind: &str, message: &str) -> Value {
    json!({"op": "refuse", "kind": kind, "message": message})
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
    let output = Shared::default();
    let result = serve(Cursor::new(input), output.clone());
    let bytes = output.0.lock().expect("output is not poisoned").clone();
    let mut responses = Vec::new();
    let mut rest = bytes.as_slice();
    while !rest.is_empty() {
        let len = u32::from_be_bytes(rest[..4].try_into().expect("four bytes")) as usize;
        responses.push(serde_json::from_slice(&rest[4..4 + len]).expect("response is JSON"));
        rest = &rest[4 + len..];
    }
    (responses, result)
}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .expect("output is not poisoned")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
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
