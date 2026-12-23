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

const READ_AT: &str = "readAt";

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

    pub fn items(&self) -> impl Iterator<Item = &Value> {
        self.inherited.iter().chain(&self.turn_items)
    }

    pub fn read_at(&mut self, event: &str, id: &Value) -> Option<u64> {
        find(self.list(event)?, id)?[READ_AT].as_u64()
    }

    pub fn older(&mut self, page: &mut Value, sequence: u64) -> Self {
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
        let mut older = Self {
            turn_items: own,
            inherited: inherited(other),
            messages: list("messages"),
            subagents: list("subagents"),
            ..Self::default()
        };
        let mut held: HashMap<String, &mut Value> = self
            .subagents
            .iter_mut()
            .filter_map(|held| Some((held["id"].as_str()?.to_owned(), held)))
            .collect();
        for older in &mut older.subagents {
            if let Some(held) = older["id"].as_str().and_then(|id| held.get_mut(id)) {
                keep_omitted(held, older);
            }
        }
        for (older, held) in older.paged().into_iter().zip(self.paged()) {
            let held: HashSet<&str> = held.iter().filter_map(|held| held["id"].as_str()).collect();
            older.retain_mut(|record| {
                if let Some(fields) = record.as_object_mut() {
                    fields.insert(READ_AT.to_owned(), sequence.into());
                }
                record["id"].as_str().is_none_or(|id| !held.contains(id))
            });
        }
        older
    }

    fn paged(&mut self) -> [&mut Vec<Value>; 4] {
        [
            &mut self.turn_items,
            &mut self.inherited,
            &mut self.messages,
            &mut self.subagents,
        ]
    }

    pub fn prepend(&mut self, mut older: Self) {
        for (list, older) in self.paged().into_iter().zip(older.paged()) {
            list.splice(0..0, older.drain(..));
        }
        self.arrange();
    }

    pub fn arrange(&mut self) -> bool {
        let ordinal = |item: &Value| item["ordinal"].as_u64();
        let arranged = self.turn_items.is_sorted_by_key(ordinal);
        if !arranged {
            self.turn_items.sort_by_key(ordinal);
        }
        !arranged
    }

    fn list(&mut self, event: &str) -> Option<&mut Vec<Value>> {
        Some(match event {
            "run.created" | "run.updated" => &mut self.runs,
            "run-attempt.created" | "run-attempt.updated" => &mut self.attempts,
            "provider-thread.updated" => &mut self.provider_threads,
            "provider-turn.updated" => &mut self.provider_turns,
            "runtime-request.updated" => &mut self.runtime_requests,
            "message.updated" => &mut self.messages,
            "turn-item.updated" => &mut self.turn_items,
            "checkpoint.captured" => &mut self.checkpoints,
            "checkpoint-scope.created" => &mut self.scopes,
            "subagent.updated" => &mut self.subagents,
            "provider-session.attached" | "provider-session.updated" => &mut self.provider_sessions,
            "context-transfer.created" | "context-transfer.updated" => &mut self.context_transfers,
            _ => return None,
        })
    }

    pub fn weight_at(&mut self, event: &str, id: &Value) -> usize {
        if let Some(list) = self.list(event) {
            find(list, id).map_or(0, size)
        } else if event == "provider-session.detached" {
            weigh(&self.provider_sessions)
        } else {
            size(&self.thread)
        }
    }

    pub fn weight(&self) -> usize {
        let lists = [
            &self.inherited,
            &self.turn_items,
            &self.messages,
            &self.subagents,
        ];
        self.fixed_weight() + lists.map(|list| weigh(list)).iter().sum::<usize>()
    }

    pub fn fixed_weight(&self) -> usize {
        let lists = [
            &self.runs,
            &self.attempts,
            &self.provider_threads,
            &self.provider_turns,
            &self.runtime_requests,
            &self.checkpoints,
            &self.scopes,
            &self.provider_sessions,
            &self.context_transfers,
        ];
        size(&self.thread) + lists.map(|list| weigh(list)).iter().sum::<usize>()
    }

    pub fn keep_newest(
        &mut self,
        items: usize,
        bytes: usize,
        open: &HashSet<String>,
    ) -> Option<u64> {
        let is_open = |item: &Value| item["id"].as_str().is_some_and(|id| open.contains(id));
        let named_size = |item: &Value| size(item) + item["id"].as_str().map_or(0, str::len);
        let queued = self
            .runs
            .iter()
            .filter(|run| unfinished(run))
            .map(|run| &run["userMessageId"]);
        let mut messages = Named::new(&self.messages);
        let mut subagents = Named::new(&self.subagents);
        let mut weight: usize = queued.map(|id| messages.keep(id)).sum();
        let all: Vec<&Value> = self.items().collect();
        for item in all.iter().filter(|item| is_open(item)) {
            weight += named_size(item)
                + messages.keep(&item["messageId"])
                + subagents.keep(&item["subagentId"]);
        }
        let mut count = all.iter().filter(|item| is_open(item)).count();
        let mut cut = all.len();
        for (index, item) in all.iter().enumerate().rev() {
            if !is_open(item) {
                let more = named_size(item)
                    + messages.missing(&item["messageId"])
                    + subagents.missing(&item["subagentId"]);
                let newest = cut == all.len();
                if !newest && (count >= items || weight + more > bytes) {
                    break;
                }
                weight += more;
                count += 1;
                messages.keep(&item["messageId"]);
                subagents.keep(&item["subagentId"]);
            }
            cut = index;
        }
        let edge = (cut >= self.inherited.len())
            .then(|| all[cut..].iter().find_map(|item| item["ordinal"].as_u64()))
            .flatten();
        let (messages, subagents) = (messages.kept, subagents.kept);
        let named = |kept: &HashSet<String>, record: &Value| {
            record["id"].as_str().is_some_and(|id| kept.contains(id))
        };
        let mut index = 0;
        for list in [&mut self.inherited, &mut self.turn_items] {
            list.retain(|item| {
                index += 1;
                index > cut || is_open(item)
            });
        }
        self.messages.retain(|record| named(&messages, record));
        self.subagents.retain(|record| named(&subagents, record));
        edge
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
            _ => self.list(kind),
        };
        if let Some(list) = list {
            upsert(list, payload);
        }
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

fn keep_omitted(agent: &mut Value, before: &mut Value) {
    for (omitted, body) in [("promptOmitted", "prompt"), ("resultOmitted", "result")] {
        if agent[omitted] == true && before[omitted] != true && !before[body].is_null() {
            agent[body] = take(before, body);
            if let Some(fields) = agent.as_object_mut() {
                fields.remove(omitted);
            }
        }
    }
}

pub(crate) fn size(value: &Value) -> usize {
    crate::util::json_size(value)
}

fn weigh(list: &[Value]) -> usize {
    list.iter().map(size).sum()
}

struct Named {
    sizes: HashMap<String, usize>,
    kept: HashSet<String>,
}

impl Named {
    fn new(list: &[Value]) -> Self {
        let sizes = list
            .iter()
            .filter_map(|record| Some((record["id"].as_str()?.to_owned(), size(record))))
            .collect();
        Self {
            sizes,
            kept: HashSet::new(),
        }
    }

    fn missing(&self, id: &Value) -> usize {
        id.as_str()
            .filter(|id| !self.kept.contains(*id))
            .and_then(|id| self.sizes.get(id))
            .copied()
            .unwrap_or_default()
    }

    fn keep(&mut self, id: &Value) -> usize {
        let more = self.missing(id);
        self.kept.extend(id.as_str().map(str::to_owned));
        more
    }
}

pub(crate) fn unfinished(run: &Value) -> bool {
    matches!(
        run["status"].as_str(),
        Some("preparing" | "queued" | "starting" | "running" | "waiting")
    )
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
