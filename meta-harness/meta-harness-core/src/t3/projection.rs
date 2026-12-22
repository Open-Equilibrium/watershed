use std::collections::{HashMap, HashSet};

use serde_json::Value;

#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
#[serde(default, rename_all = "camelCase")]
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
    #[serde(skip_serializing, rename = "checkpointScopes")]
    pub scopes: Vec<Value>,
    #[serde(skip_serializing)]
    pub subagents: Vec<Value>,
    #[serde(skip_serializing)]
    pub provider_sessions: Vec<Value>,
    #[serde(skip_serializing)]
    pub context_transfers: Vec<Value>,
    #[serde(skip_serializing, rename = "visibleTurnItems")]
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
    pub fn from_snapshot(mut snapshot: Value) -> Self {
        let Some(fields) = snapshot.as_object_mut() else {
            return Self::default();
        };
        fields.retain(|name, value| name == "thread" || value.is_array());
        let mut projection: Self =
            serde_json::from_value(snapshot).expect("projection lists contain JSON values");
        projection.inherited = inherited(std::mem::take(&mut projection.inherited));
        projection
    }

    pub fn prepend(&mut self, page: &mut Value) {
        let mut list = |key: &str| match take(page, key) {
            Value::Array(records) => records,
            _ => Vec::new(),
        };
        let (mut own, other): (Vec<_>, Vec<_>) = list("items")
            .into_iter()
            .partition(|row| row["visibility"] == "local");
        for row in &mut own {
            *row = take(row, "item");
        }
        before(&mut self.turn_items, own);
        before(&mut self.inherited, inherited(other));
        before(&mut self.messages, list("messages"));
        let mut subagents = list("subagents");
        for older in &mut subagents {
            if let Some(held) = self.subagents.iter_mut().find(|it| it["id"] == older["id"]) {
                keep_omitted(held, older);
            }
        }
        before(&mut self.subagents, subagents);
    }

    pub fn weight(&self) -> usize {
        [
            &self.inherited,
            &self.turn_items,
            &self.messages,
            &self.subagents,
        ]
        .into_iter()
        .flatten()
        .map(size)
        .sum()
    }

    pub fn weight_of(&self, event: &str, id: &Value) -> usize {
        let list = match event {
            "turn-item.updated" => &self.turn_items,
            "message.updated" => &self.messages,
            "subagent.updated" => &self.subagents,
            _ => return 0,
        };
        find(list, id).map_or(0, size)
    }

    pub fn keep_newest(&mut self, items: usize, bytes: usize) {
        let named = |list: &[Value]| -> HashMap<String, usize> {
            list.iter()
                .filter_map(|record| Some((record["id"].as_str()?.to_owned(), size(record))))
                .collect()
        };
        let (messages, subagents) = (named(&self.messages), named(&self.subagents));
        let of = |sizes: &HashMap<String, usize>, id: &Value| {
            id.as_str().and_then(|id| sizes.get(id)).copied()
        };
        let mut weight = 0;
        let kept = self
            .inherited
            .iter()
            .chain(&self.turn_items)
            .rev()
            .take(items)
            .take_while(|item| {
                let first = weight == 0;
                weight += size(item)
                    + of(&messages, &item["messageId"]).unwrap_or_default()
                    + of(&subagents, &item["subagentId"]).unwrap_or_default();
                first || weight <= bytes
            })
            .count();
        let own = kept.min(self.turn_items.len());
        self.turn_items.drain(..self.turn_items.len() - own);
        let inherited = self.inherited.len() - (kept - own);
        self.inherited.drain(..inherited);
        let named: HashSet<&str> = self
            .inherited
            .iter()
            .chain(&self.turn_items)
            .flat_map(|item| [&item["messageId"], &item["subagentId"]])
            .filter_map(Value::as_str)
            .collect();
        let held = |record: &Value| record["id"].as_str().is_some_and(|id| named.contains(id));
        self.messages.retain(held);
        self.subagents.retain(held);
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
                let now = &self.messages[update.index];
                return Change::Message(update.before.is_none_or(|before| {
                    ["text", "attachments", "context"]
                        .iter()
                        .any(|part| before[*part] != now[*part])
                }));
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
                    keep_omitted(&mut self.subagents[update.index], &mut before);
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

fn inherited(mut rows: Vec<Value>) -> Vec<Value> {
    rows.retain_mut(|row| {
        if row["visibility"] == "local" {
            return false;
        }
        *row = take(row, "item");
        row.as_object_mut()
            .map(|item| item.insert("inherited".to_owned(), true.into()))
            .is_some()
    });
    rows
}

fn before(list: &mut Vec<Value>, mut older: Vec<Value>) {
    let held: HashSet<&str> = list.iter().filter_map(|held| held["id"].as_str()).collect();
    older.retain(|record| record["id"].as_str().is_none_or(|id| !held.contains(id)));
    list.splice(0..0, older);
}

fn keep_omitted(agent: &mut Value, before: &mut Value) {
    for (omitted, body) in [("promptOmitted", "prompt"), ("resultOmitted", "result")] {
        if agent[omitted] == true && before[omitted] != true {
            agent[body] = take(before, body);
            if let Some(fields) = agent.as_object_mut() {
                fields.remove(omitted);
            }
        }
    }
}

pub(crate) fn size(value: &Value) -> usize {
    value.to_string().len()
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
