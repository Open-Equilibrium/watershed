use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::context_record;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ThreadReference {
    pub environment: String,
    pub thread: String,
    pub title: String,
}

pub(crate) fn entry(reference: &ThreadReference) -> (String, Value) {
    let label = match context_record::label(&reference.title) {
        label if label.is_empty() => "Chat".to_owned(),
        label => label,
    };
    let record = json!({
        "environmentId": reference.environment,
        "threadId": reference.thread,
        "title": label,
    });
    context_record::entry("thread", crate::t3::fresh_id("ctx"), label, record)
}
