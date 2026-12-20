use std::collections::HashMap;

use serde_json::Value;

#[derive(Debug, Clone, Default)]
pub(crate) struct Projection {
    pub thread: Value,
    pub runs: Vec<Value>,
    pub attempts: Vec<Value>,
    pub provider_threads: Vec<Value>,
    pub provider_turns: Vec<Value>,
    pub runtime_requests: Vec<Value>,
    pub messages: Vec<Value>,
    pub turn_items: Vec<Value>,
    pub checkpoints: Vec<Value>,
    pub scopes: Vec<Value>,
    pub subagents: Vec<Value>,
    pub provider_sessions: Vec<Value>,
    pub context_transfers: Vec<Value>,
    pub inherited: Vec<Value>,
}

#[derive(Debug)]
pub(crate) struct Update {
    pub index: usize,
    pub before: Option<Value>,
}

#[derive(Debug)]
pub(crate) enum Change {
    Thread,
    Run(Update),
    TurnItem(Update),
    ProviderTurn(usize),
    RuntimeRequest(Update),
    Checkpoint,
    Message(bool),
    Other,
}

fn take(value: &mut Value, key: &str) -> Value {
    value.get_mut(key).map(Value::take).unwrap_or_default()
}

impl Projection {
    pub fn from_snapshot(mut projection: Value) -> Self {
        let thread = take(&mut projection, "thread");
        let mut list = |key: &str| match take(&mut projection, key) {
            Value::Array(values) => values,
            _ => Vec::new(),
        };
        Self {
            thread,
            runs: list("runs"),
            attempts: list("attempts"),
            provider_threads: list("providerThreads"),
            provider_turns: list("providerTurns"),
            runtime_requests: list("runtimeRequests"),
            messages: list("messages"),
            turn_items: list("turnItems"),
            checkpoints: list("checkpoints"),
            scopes: list("checkpointScopes"),
            subagents: list("subagents"),
            provider_sessions: list("providerSessions"),
            context_transfers: list("contextTransfers"),
            inherited: list("visibleTurnItems")
                .into_iter()
                .filter(|row| row["visibility"] != "local")
                .map(|mut row| take(&mut row, "item"))
                .collect(),
        }
    }

    pub fn apply(&mut self, mut event: Value) -> Change {
        let payload = take(&mut event, "payload");
        let kind = event["type"].as_str().unwrap_or_default();
        let list = match kind {
            "run.created" | "run.updated" => return Change::Run(upsert(&mut self.runs, payload)),
            "turn-item.updated" => return Change::TurnItem(upsert(&mut self.turn_items, payload)),
            "runtime-request.updated" => {
                return Change::RuntimeRequest(upsert(&mut self.runtime_requests, payload));
            }
            "message.updated" => {
                let update = upsert(&mut self.messages, payload);
                return Change::Message(
                    update
                        .before
                        .is_none_or(|m| m["text"] != self.messages[update.index]["text"]),
                );
            }
            "provider-turn.updated" => {
                let update = upsert(&mut self.provider_turns, payload);
                let turn = &mut self.provider_turns[update.index];
                if turn["tokenUsage"].is_null()
                    && let Some(mut before) = update.before
                {
                    turn["tokenUsage"] = take(&mut before, "tokenUsage");
                }
                return Change::ProviderTurn(update.index);
            }
            "subagent.updated" => {
                let update = upsert(&mut self.subagents, payload);
                if let Some(mut before) = update.before {
                    let agent = &mut self.subagents[update.index];
                    for (omitted, body) in
                        [("promptOmitted", "prompt"), ("resultOmitted", "result")]
                    {
                        if agent[omitted] == true && before[omitted] != true {
                            agent[body] = take(&mut before, body);
                            if let Some(fields) = agent.as_object_mut() {
                                fields.remove(omitted);
                            }
                        }
                    }
                }
                return Change::Other;
            }
            "checkpoint.captured" => {
                upsert(&mut self.checkpoints, payload);
                return Change::Checkpoint;
            }
            "provider-session.detached" => {
                self.provider_sessions
                    .retain(|session| session["id"] != payload["providerSessionId"]);
                return Change::Other;
            }
            "thread.pull-request-link-updated" => {
                self.link_pull_request(payload);
                return Change::Thread;
            }
            _ if kind.starts_with("thread.") => {
                self.thread = payload;
                return Change::Thread;
            }
            "run-attempt.created" | "run-attempt.updated" => &mut self.attempts,
            "provider-thread.updated" => &mut self.provider_threads,
            "checkpoint-scope.created" => &mut self.scopes,
            "provider-session.attached" | "provider-session.updated" => &mut self.provider_sessions,
            "context-transfer.created" | "context-transfer.updated" => &mut self.context_transfers,
            _ => return Change::Other,
        };
        upsert(list, payload);
        Change::Other
    }

    fn link_pull_request(&mut self, link: Value) {
        let Some(list) = self.thread["pullRequests"].as_array_mut() else {
            self.thread["pullRequests"] = Value::Array(vec![link]);
            return;
        };
        let same = |other: &Value| {
            ["host", "repository", "number"]
                .iter()
                .all(|key| other[key] == link[key])
        };
        match list.iter_mut().find(|other| same(other)) {
            Some(other) => *other = link,
            None => list.push(link),
        }
    }

    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "thread": self.thread,
            "runs": self.runs,
            "attempts": self.attempts,
            "providerThreads": self.provider_threads,
            "providerTurns": self.provider_turns,
            "runtimeRequests": self.runtime_requests,
            "messages": self.messages,
            "turnItems": self.turn_items,
            "checkpoints": self.checkpoints,
        })
    }

    pub fn prompts(&self) -> HashMap<&str, &str> {
        let items = self
            .turn_items
            .iter()
            .filter(|i| i["type"] == "user_message")
            .filter_map(|i| Some((i["messageId"].as_str()?, i["text"].as_str()?)));
        let messages = self
            .messages
            .iter()
            .filter_map(|m| Some((m["id"].as_str()?, m["text"].as_str()?)));
        items.chain(messages).collect()
    }

    pub fn run(&self, id: &Value) -> Option<&Value> {
        find(&self.runs, id)
    }

    pub fn visible(&self, item: &Value) -> bool {
        let Some(run) = self.run(&item["runId"]) else {
            return true;
        };
        match run["status"].as_str() {
            Some("rolled_back") => false,
            Some("cancelled") => {
                !(item["type"] == "user_message" && item["inputIntent"] == "queued_turn")
            }
            _ => true,
        }
    }
}

fn find<'a>(list: &'a [Value], id: &Value) -> Option<&'a Value> {
    list.iter().rev().find(|record| &record["id"] == id)
}

fn upsert(list: &mut Vec<Value>, value: Value) -> Update {
    if let Some(index) = list.iter().rposition(|record| record["id"] == value["id"]) {
        Update {
            index,
            before: Some(std::mem::replace(&mut list[index], value)),
        }
    } else {
        let index = list.len();
        list.push(value);
        Update {
            index,
            before: None,
        }
    }
}

pub fn prompt_of<'a>(prompts: &HashMap<&str, &'a str>, run: &Value) -> &'a str {
    run["userMessageId"]
        .as_str()
        .and_then(|id| prompts.get(id).copied())
        .unwrap_or_default()
}
