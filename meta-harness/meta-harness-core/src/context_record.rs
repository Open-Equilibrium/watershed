use serde_json::{Value, json};

pub(crate) const SHORT_MAX: usize = 2048;
pub(crate) const LABEL_MAX: usize = 200;

pub(crate) fn label(raw: &str) -> String {
    let cleaned = crate::util::collapse(&raw.replace(['[', ']', '\\', '\r', '\n'], " "));
    crate::util::prefix(&cleaned, LABEL_MAX).to_owned()
}

pub(crate) fn entry(kind: &str, id: String, label: String, mut record: Value) -> (String, Value) {
    let reference = format!("[{label}](t3-context://v1/{kind}/{id})");
    record["version"] = json!(1);
    record["contextId"] = Value::String(id);
    record["kind"] = json!(kind);
    record["label"] = Value::String(label);
    (reference, record)
}
