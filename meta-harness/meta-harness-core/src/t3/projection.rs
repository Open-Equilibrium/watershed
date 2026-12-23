use std::collections::HashMap;

use serde_json::{Value, json};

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
    #[serde(skip)]
    lengths: HashMap<Place, usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Place {
    Message(usize),
    TurnItem(usize),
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
    Grown { item: Option<usize>, text: String },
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
        projection.inherited.retain_mut(|row| {
            if row["visibility"] == "local" {
                return false;
            }
            *row = take(row, "item");
            row.as_object_mut()
                .map(|item| item.insert("inherited".to_owned(), true.into()))
                .is_some()
        });
        projection
    }

    pub fn apply(&mut self, mut event: Value) -> Change {
        let payload = take(&mut event, "payload");
        let kind = event["type"].as_str().unwrap_or_default();
        let list = match kind {
            "run.created" | "run.updated" => return Change::Run(upsert(&mut self.runs, payload)),
            "turn-item.updated" => {
                let update = upsert(&mut self.turn_items, payload);
                self.lengths.remove(&Place::TurnItem(update.index));
                return Change::TurnItem(update);
            }
            "runtime-request.updated" => {
                return Change::RuntimeRequest(upsert(&mut self.runtime_requests, payload));
            }
            "message.updated" => {
                let update = upsert(&mut self.messages, payload);
                self.lengths.remove(&Place::Message(update.index));
                let now = &self.messages[update.index];
                let changes_a_prompt = now["role"] != "assistant"
                    && update.before.is_none_or(|before| {
                        ["text", "attachments", "context"]
                            .iter()
                            .any(|part| before[*part] != now[*part])
                    });
                return Change::Message(changes_a_prompt);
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

    pub fn append(&mut self, delta: &Value) -> Option<Change> {
        let at = present(&delta["updatedAt"], &delta["occurredAt"]);
        let mirror = &delta["mirrorItemId"];
        let mirror_at = present(&delta["mirrorUpdatedAt"], at);
        let (message, item, item_at) = match delta["target"].as_str()? {
            "message" => (
                Some(position(&self.messages, &delta["id"])?),
                mirror,
                mirror_at,
            ),
            "plan" => (None, mirror, mirror_at),
            "turn-item" if mirror.is_null() => (None, &delta["id"], at),
            _ => return None,
        };
        let item = match item {
            Value::Null => None,
            id => Some(position(&self.turn_items, id)?),
        };
        let places = [
            message.map(|index| (Place::Message(index), at)),
            item.map(|index| (Place::TurnItem(index), item_at)),
        ];
        let places: Vec<(Place, &Value)> = places.into_iter().flatten().collect();
        let (offset, text) = (delta["offset"].as_u64()?, delta["chunk"].as_str()?);
        let ends = places
            .iter()
            .all(|(place, _)| self.length(*place).is_some_and(|length| length == offset));
        if places.is_empty() || delta["done"] == true || !ends {
            return None;
        }
        for (place, at) in places {
            let record = self.record(place);
            if let Some(Value::String(written)) = streamed(record).map(|key| &mut record[key]) {
                written.push_str(text);
            }
            record["updatedAt"] = at.clone();
            *self.lengths.entry(place).or_default() += crate::util::units(text);
        }
        let text = text.to_owned();
        Some(Change::Grown { item, text })
    }

    fn record(&mut self, place: Place) -> &mut Value {
        match place {
            Place::Message(index) => &mut self.messages[index],
            Place::TurnItem(index) => &mut self.turn_items[index],
        }
    }

    fn length(&mut self, place: Place) -> Option<u64> {
        let record = self.record(place);
        let key = streamed(record)?;
        let known = self.lengths.get(&place).copied();
        let length = known.or_else(|| {
            let text = self.record(place)[key].as_str()?;
            Some(crate::util::units(text))
        })?;
        self.lengths.insert(place, length);
        u64::try_from(length).ok()
    }

    pub fn written_out(&self, delta: &Value) -> Option<Vec<Value>> {
        let at = present(&delta["updatedAt"], &delta["occurredAt"]);
        let item = |id: &Value, at: &Value| {
            let kind = "turn-item.updated";
            grown(&self.turn_items, id, delta, at)
                .map(|item| json!({"type": kind, "payload": item}))
        };
        let mut events = Vec::new();
        match delta["target"].as_str()? {
            "message" => {
                let message = grown(&self.messages, &delta["id"], delta, at)?;
                events.push(json!({"type": "message.updated", "payload": message}));
            }
            "turn-item" => events.push(item(&delta["id"], at)?),
            "plan" => {}
            _ => return None,
        }
        let mirror = &delta["mirrorItemId"];
        if !mirror.is_null() {
            events.push(item(mirror, present(&delta["mirrorUpdatedAt"], at))?);
        }
        Some(events)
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

fn position(list: &[Value], id: &Value) -> Option<usize> {
    list.iter().rposition(|record| &record["id"] == id)
}

fn find<'a>(list: &'a [Value], id: &Value) -> Option<&'a Value> {
    position(list, id).map(|index| &list[index])
}

fn streamed(record: &Value) -> Option<&'static str> {
    let key = match record["type"].as_str() {
        None if record["role"] == "assistant" => "text",
        Some("assistant_message" | "reasoning") if record["mcpSignIn"].is_null() => "text",
        Some("proposed_plan") if record["text"].is_null() => "markdown",
        _ => return None,
    };
    record[key].is_string().then_some(key)
}

fn present<'a>(value: &'a Value, otherwise: &'a Value) -> &'a Value {
    if value.is_null() { otherwise } else { value }
}

fn grown(list: &[Value], id: &Value, delta: &Value, at: &Value) -> Option<Value> {
    let mut record = find(list, id)?.clone();
    let field = if record["type"] == "proposed_plan" {
        "markdown"
    } else {
        "text"
    };
    let mut text = record[field].as_str()?.to_owned();
    text.truncate(utf16_end(&text, delta["offset"].as_u64()?)?);
    text.push_str(delta["chunk"].as_str()?);
    record[field] = text.into();
    record["updatedAt"] = at.clone();
    if delta["done"] == true {
        record["streaming"] = false.into();
        if record.get("status").is_some() {
            record["status"] = "completed".into();
            record["completedAt"] = at.clone();
        }
    }
    Some(record)
}

fn utf16_end(text: &str, units: u64) -> Option<usize> {
    let mut left = usize::try_from(units).ok()?;
    for (index, letter) in text.char_indices() {
        if left == 0 {
            return Some(index);
        }
        left = left.checked_sub(letter.len_utf16())?;
    }
    (left == 0).then_some(text.len())
}

fn upsert(list: &mut Vec<Value>, value: Value) -> Update {
    if let Some(index) = position(list, &value["id"]) {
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
