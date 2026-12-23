use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Thread;
use super::record::file;
use crate::Attachment;
use crate::t3::Projection;

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub enum QueuedSource {
    #[default]
    User,
    Routine {
        task: String,
    },
    Agent {
        thread: Option<String>,
        environment: Option<String>,
        title: Option<String>,
    },
    Host,
    Completion,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct QueuedMessage {
    pub source: QueuedSource,
    pub files: Vec<Attachment>,
    pub has_context: bool,
}

pub(super) fn messages(projection: &Projection) -> HashMap<&str, &Value> {
    projection
        .messages
        .iter()
        .filter_map(|message| Some((message["id"].as_str()?, message)))
        .collect()
}

pub(super) fn unwritten(messages: &HashMap<&str, &Value>, run: &Value) -> bool {
    run["status"] == "queued"
        && !run["userMessageId"]
            .as_str()
            .is_some_and(|id| messages.contains_key(id))
}

pub(super) fn queued_message(
    messages: &HashMap<&str, &Value>,
    run: &Value,
) -> Option<QueuedMessage> {
    if run["status"] != "queued" {
        return None;
    }
    let message = run["userMessageId"]
        .as_str()
        .and_then(|id| messages.get(id).copied())
        .unwrap_or(&Value::Null);
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    Some(QueuedMessage {
        source: source(message),
        files: list(&message["attachments"])
            .iter()
            .filter_map(file)
            .collect(),
        has_context: list(&message["context"]["records"])
            .iter()
            .any(|record| !matches!(record["kind"].as_str(), Some("image" | "file" | "response"))),
    })
}

fn source(message: &Value) -> QueuedSource {
    let text = |value: &Value| value.as_str().map(str::to_owned);
    if message["delegatedCompletion"].is_object() || message["notification"].is_object() {
        return QueuedSource::Completion;
    }
    if let Some(task) = text(&message["scheduledTaskId"]) {
        return QueuedSource::Routine { task };
    }
    if message["createdBy"] != "agent" {
        return QueuedSource::User;
    }
    if message["creationSource"] == "server" {
        return QueuedSource::Host;
    }
    let linked = &message["linkedSender"];
    QueuedSource::Agent {
        thread: text(&linked["threadId"]).or_else(|| text(&message["senderThreadId"])),
        environment: text(&linked["environmentId"]),
        title: text(&linked["title"]),
    }
}

pub(super) fn position(run: &Value) -> Option<u64> {
    run["queuePosition"]
        .as_u64()
        .or_else(|| run["ordinal"].as_u64())
}

impl Thread {
    pub async fn move_queued(&self, turn: u64, before: Option<u64>) -> Result<(), String> {
        let (run, before) = {
            let state = self.state();
            let runs = &state.projection.runs;
            let before = before.map(|turn| Self::queued(runs, turn)).transpose()?;
            (Self::queued(runs, turn)?, before)
        };
        self.dispatch(json!({"type": "queued-run.reorder", "runId": run, "beforeRunId": before}))
            .await
    }
}
