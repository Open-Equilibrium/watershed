use std::collections::BTreeMap;

use serde_json::Value;

use crate::host::each;

pub(crate) fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

pub(crate) fn shown<T: From<String>>(value: &Value) -> T {
    text(value).into()
}

pub(crate) fn optional<T: From<String>>(value: &Value) -> Option<T> {
    value.as_str().map(|text| text.to_owned().into())
}

pub(crate) fn trimmed<T: From<String>>(value: &Value) -> Option<T> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| text.to_owned().into())
}

pub(crate) fn filled(value: &Value) -> Option<String> {
    optional(value).filter(|text: &String| !text.is_empty())
}

pub(super) fn searched(query: Option<&str>) -> Option<&str> {
    query.map(str::trim).filter(|query| !query.is_empty())
}

pub(super) fn number(value: &Value) -> u64 {
    value.as_u64().unwrap_or_default()
}

pub(super) fn optional_count(value: &Value) -> Option<u32> {
    value.as_u64().map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

pub(crate) fn count(value: &Value) -> u32 {
    optional_count(value).unwrap_or_default()
}

pub(super) fn list<T>(value: &Value, read: impl Fn(&Value) -> T) -> Vec<T> {
    each(value).map(read).collect()
}

pub(super) fn names<T: From<String>>(value: &Value, field: &str) -> Vec<T> {
    list(value, |item| shown(&item[field]))
}

pub(super) fn strings<T: From<String>>(value: &Value) -> Vec<T> {
    each(value).filter_map(optional).collect()
}

pub(super) fn cursors(value: &Value) -> BTreeMap<String, String> {
    let cursors = value.as_object().into_iter().flatten();
    cursors
        .filter_map(|(key, cursor)| Some((key.clone(), optional(cursor)?)))
        .collect()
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
