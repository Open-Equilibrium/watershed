use serde_json::Value;

use crate::t3::answer::{filled, text};

pub(crate) fn searched(query: Option<&str>) -> Option<&str> {
    query.map(str::trim).filter(|query| !query.is_empty())
}

pub(super) fn problem_of(error: &Value) -> String {
    let message = text(&error["message"]);
    match filled(&error["projectTitle"]) {
        Some(title) => format!("{title}: {message}"),
        None => message,
    }
}

pub(super) fn failure_of(error: &str) -> Value {
    let mut cause: Value = serde_json::from_str(error).unwrap_or_default();
    cause
        .pointer_mut("/0/error")
        .map(Value::take)
        .unwrap_or_default()
}

pub(super) fn with(mut payload: Value, fields: Value) -> Value {
    if let Value::Object(fields) = fields {
        for (name, value) in fields {
            if !value.is_null() {
                payload[name] = value;
            }
        }
    }
    payload
}
