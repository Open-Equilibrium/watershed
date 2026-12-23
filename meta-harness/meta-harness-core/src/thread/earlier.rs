use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use serde_json::{Value, json};

use super::record::{
    at, attached, describe, duration, ended, mcp_sign_in, status_of, text_of, turn_of,
};
use super::setup::stopped_setup;
use super::stream::{chat_item, item_id, remembered};
use super::{ChatItem, Snapshot, State, Thread, subscribe};
use crate::event::AgentEvent;
use crate::statistics::Work;
use crate::t3::{Client, Pause, Projection, items_of};
use crate::util::lock;

const ITEM: &str = "turn-item.updated";
const RECORDS: [&str; 8] = [
    "attempts",
    "checkpointScopes",
    "checkpoints",
    "contextTransfers",
    "providerTurns",
    "runs",
    "runtimeRequests",
    "subagents",
];

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct EarlierItems {
    pub items: Vec<ChatItem>,
    pub cursor: Option<String>,
    pub sequence: u64,
}

#[derive(Default)]
pub(super) struct Edge {
    pub cursor: Option<String>,
    running: Vec<String>,
    floor: u64,
    passed: u64,
    since: u64,
    missed: u64,
    work: Option<Counted>,
    recalled: bool,
}

struct Counted {
    sequence: u64,
    runs: HashMap<String, Work>,
}

#[derive(Default)]
pub(super) struct Reads {
    running: usize,
    late: HashMap<String, (u64, Value)>,
    passed: Vec<Value>,
}

struct Reading<'a>(&'a Mutex<State>);

impl<'a> Reading<'a> {
    fn start(state: &'a Mutex<State>) -> Self {
        lock(state).reads.running += 1;
        Self(state)
    }
}

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        let reads = &mut lock(self.0).reads;
        reads.running -= 1;
        if reads.running == 0 {
            reads.late.clear();
        }
    }
}

fn ordinal(item: &Value) -> Option<u64> {
    item["ordinal"].as_u64()
}

fn asks(item: &Value) -> bool {
    item["secretStatus"] == "pending"
        || matches!(
            item["type"].as_str(),
            Some("approval_request" | "user_input_request")
        ) && !ended(item)
}

impl Edge {
    pub fn of(snapshot: &Value) -> Self {
        let cursor = snapshot["historyCursor"].as_str();
        let Some(cursor) = cursor.filter(|_| snapshot["hasMoreHistory"] == true) else {
            return Self::default();
        };
        let rows = crate::host::each(&snapshot["projection"]["visibleTurnItems"]);
        let own = rows.filter(|row| row["visibility"] == "local");
        let lowest = own.filter_map(|row| ordinal(&row["item"])).min();
        let after = snapshot["latestLocalTurnOrdinal"].as_u64();
        let floor = lowest.or(after.map(|latest| latest + 1));
        let sequence = snapshot["snapshotSequence"].as_u64().unwrap_or_default();
        let held = crate::host::each(&snapshot["projection"]["turnItems"]);
        let held: HashSet<_> = held.filter_map(|item| item["id"].as_str()).collect();
        let nodes = crate::host::each(&snapshot["projection"]["nodes"]);
        let running = nodes.filter(|node| node["status"] == "running");
        let running =
            running.filter_map(|node| node["id"].as_str()?.strip_prefix("node:provider:"));
        let running = running.map(|id| format!("turn-item:provider:{id}"));
        Self {
            cursor: Some(cursor.to_owned()),
            running: running.filter(|id| !held.contains(&**id)).collect(),
            floor: floor.unwrap_or_default(),
            passed: floor.unwrap_or_default(),
            since: sequence,
            missed: sequence,
            work: None,
            recalled: false,
        }
    }

    fn is_recalled(&self) -> bool {
        self.recalled || self.cursor.is_none()
    }

    fn is_counted(&self) -> bool {
        let counted = self.work.as_ref().map(|work| work.sequence);
        self.cursor.is_none() || counted >= Some(self.missed)
    }

    fn count(&mut self, whole: &Projection, sequence: u64) {
        let mut runs: HashMap<String, Work> = HashMap::new();
        for item in whole.turn_items.iter().filter(|item| self.is_above(item)) {
            if let Some(run) = item["runId"].as_str() {
                runs.entry(run.to_owned()).or_default().add(item);
            }
        }
        self.work = Some(Counted { sequence, runs });
    }

    fn statistics(&self, projection: &Projection) -> crate::Statistics {
        let runs = self.work.as_ref().map(|work| work.runs.clone());
        let held = projection.turn_items.iter();
        let held = held.filter(|item| !self.is_above(item));
        crate::statistics::statistics(projection, runs.unwrap_or_default(), held)
    }

    pub fn is_above(&self, item: &Value) -> bool {
        ordinal(item).is_some_and(|place| place < self.floor)
    }
}

pub(super) async fn records(client: &Client, thread: &str) -> Result<Value, String> {
    let asked = json!({"threadId": thread, "fields": RECORDS});
    client
        .call("orchestration.getThreadProjection", asked)
        .await
}

pub(super) async fn records_again(client: &Client, thread: &str) -> Option<Value> {
    let mut pause = Pause::default();
    loop {
        match records(client, thread).await {
            Ok(records) => return Some(records),
            Err(_) if client.open().is_err() => return None,
            Err(_) => pause.wait().await,
        }
    }
}

pub(super) fn beyond(state: &mut State, event: &Value, sequence: u64) -> Option<Vec<AgentEvent>> {
    let item = &event["payload"];
    let place = ordinal(item).filter(|place| *place < state.edge.floor)?;
    if event["type"] != ITEM {
        return None;
    }
    state.edge.missed = sequence;
    let mut held = state.projection.turn_items.iter();
    if held.any(|held| held["id"] == item["id"]) {
        return None;
    }
    let id = item["id"].as_str()?;
    let known = state.items.contains_key(id);
    let new = !known && place >= state.edge.passed;
    if asks(item) || new && !ended(item) {
        return None;
    }
    if state.reads.running > 0 {
        let late = (sequence, item.clone());
        state.reads.late.insert(id.to_owned(), late);
    }
    let told = (known || new) && state.projection.visible(item);
    Some(if told {
        news(state, item, new)
    } else {
        Vec::new()
    })
}

fn news(state: &mut State, item: &Value, new: bool) -> Vec<AgentEvent> {
    let Some((kind, detail)) = describe(item) else {
        return Vec::new();
    };
    let turn = turn_of(&state.projection, item);
    let id = item_id(&mut state.items, state.forgotten, &item["id"]);
    let attached = attached(item);
    let mut events = vec![if new {
        AgentEvent::ItemStarted {
            turn,
            item: id,
            kind,
            detail,
            at_ms: at(item),
            attached: attached.clone(),
        }
    } else {
        AgentEvent::ItemUpdated {
            item: id,
            detail,
            attached: attached.clone(),
        }
    }];
    if ended(item) {
        events.push(AgentEvent::ItemCompleted {
            turn,
            item: id,
            kind,
            text: text_of(item).into_owned(),
            status: status_of(item),
            duration_ms: duration(item),
            at_ms: at(item),
            attached,
        });
    }
    events
}

struct Page {
    sequence: u64,
    items: Vec<Value>,
    cursor: Option<String>,
}

async fn page(
    client: &Client,
    thread: &str,
    cursor: &str,
    view: Option<&str>,
) -> Result<Page, String> {
    let mut read = client.history(thread, cursor, view).await?;
    let sequence = read["snapshotSequence"].as_u64();
    let Value::Array(rows) = read["items"].take() else {
        return Err("T3 sent a page of a thread unexpectedly.".to_owned());
    };
    let next = read["nextCursor"].as_str().map(str::to_owned);
    if next.as_deref() == Some(cursor) {
        return Err("T3 sent the same page of a thread again.".to_owned());
    }
    Ok(Page {
        sequence: sequence.unwrap_or_default(),
        items: items_of(rows),
        cursor: next.filter(|_| read["hasMoreHistory"] == true),
    })
}

fn say(projection: &mut Projection, items: &[Value]) {
    let prompts = items.iter().filter(|item| item["type"] == "user_message");
    let said = prompts.filter_map(|item| {
        let id = item["messageId"].as_str()?.to_owned();
        Some((id, item["text"].as_str()?.to_owned()))
    });
    projection.said.extend(said);
}

fn is_open(item: &Value) -> bool {
    item["inherited"] != true && (asks(item) || !ended(item))
}

fn hold(state: &Mutex<State>, since: u64, items: Vec<Value>) -> bool {
    let state = &mut *lock(state);
    if state.edge.since != since {
        return false;
    }
    say(&mut state.projection, &items);
    let mut open = Vec::new();
    for item in items {
        let late = item["id"].as_str().and_then(|id| state.reads.late.get(id));
        let item = late.map_or(item, |(_, late)| late.clone());
        let mut held = state.projection.turn_items.iter();
        if is_open(&item) && !held.any(|held| held["id"] == item["id"]) {
            open.push(item);
        }
    }
    remembered(state, open);
    true
}

async fn recall(client: &Client, thread: &str, state: &Mutex<State>) -> Result<(), String> {
    let _reading = Reading::start(state);
    let (since, mut cursor, mut running) = {
        let edge = &lock(state).edge;
        (edge.since, edge.cursor.clone(), edge.running.clone())
    };
    while let Some(from) = cursor {
        let page = page(client, thread, &from, Some("conversation")).await?;
        cursor = page.cursor;
        if !hold(state, since, page.items) {
            return Ok(());
        }
        for item in std::mem::take(&mut running) {
            let asked = json!({"threadId": thread, "itemId": item});
            let mut read = client.call("orchestration.getTurnItem", asked).await?;
            if read["item"].is_object() && !hold(state, since, vec![read["item"].take()]) {
                return Ok(());
            }
        }
    }
    let edge = &mut lock(state).edge;
    edge.recalled |= edge.since == since;
    Ok(())
}

pub(super) async fn recalled(client: &Client, thread: &str, state: &Mutex<State>) {
    let mut pause = Pause::default();
    while recall(client, thread, state).await.is_err() {
        pause.wait().await;
    }
}

impl Thread {
    pub(super) async fn recollect<T>(
        &self,
        known: impl Fn(&Self) -> Option<T>,
    ) -> Result<Option<T>, String> {
        loop {
            let recalled = self.state().edge.is_recalled();
            let known = known(self);
            if known.is_some() || recalled {
                return Ok(known);
            }
            recall(&self.client, &self.id, &self.state).await?;
        }
    }

    pub(crate) async fn earlier(&self, cursor: &str) -> Result<EarlierItems, String> {
        let _reading = Reading::start(&self.state);
        let mut page = page(&self.client, &self.id, cursor, None).await?;
        if page.sequence < self.state().edge.since {
            page = self::page(&self.client, &self.id, cursor, None).await?;
        }
        let state = &mut *self.state();
        say(&mut state.projection, &page.items);
        let own = |item: &&Value| item["inherited"] != true;
        let lowest = page.items.iter().filter(own).filter_map(ordinal).min();
        let bottom = lowest.filter(|_| page.cursor.is_some()).unwrap_or_default();
        for item in page
            .items
            .iter_mut()
            .filter(|item| item["inherited"] != true)
        {
            let late = item["id"].as_str().and_then(|id| state.reads.late.get(id));
            let mut held = state.projection.turn_items.iter();
            if let Some((_, late)) = late.filter(|(sequence, _)| *sequence > page.sequence) {
                *item = late.clone();
            } else if let Some(held) = held.find(|held| held["id"] == item["id"]) {
                *item = held.clone();
            }
        }
        let new = state.reads.late.values().filter(|(sequence, item)| {
            let place = ordinal(item);
            *sequence > page.sequence
                && place >= Some(bottom)
                && place < Some(state.edge.passed)
                && !page.items.iter().any(|known| known["id"] == item["id"])
        });
        let new: Vec<Value> = new.map(|(_, item)| item.clone()).collect();
        for item in new {
            let after = page
                .items
                .iter()
                .position(|other| ordinal(other) > ordinal(&item));
            page.items.insert(after.unwrap_or(page.items.len()), item);
        }
        state.edge.passed = state.edge.passed.min(bottom);
        for item in &page.items {
            if item["type"] == "command_execution" || mcp_sign_in(item).is_some() {
                state.reads.pass(item);
            }
        }
        let items = page.items.iter();
        let items = items
            .filter(|item| item["inherited"] == true || state.projection.visible(item))
            .filter_map(|item| {
                chat_item(&state.projection, &mut state.items, state.forgotten, item)
            })
            .collect();
        page.items.retain(|item| {
            let mut held = state.projection.turn_items.iter();
            item["inherited"] != true
                && stopped_setup(item)
                && !held.any(|held| held["id"] == item["id"])
        });
        if !page.items.is_empty() {
            remembered(state, page.items);
        }
        Ok(EarlierItems {
            items,
            cursor: page.cursor,
            sequence: state.sequence,
        })
    }

    pub(crate) async fn complete(
        &self,
        snapshot: &mut Snapshot,
        through: Option<u64>,
    ) -> Result<(), String> {
        let Some(through) = through else {
            return Ok(());
        };
        let reaches = |items: &[ChatItem]| items.iter().any(|item| item.turn.0 < through);
        let mut pages: Vec<Vec<ChatItem>> = Vec::new();
        while let Some(cursor) = &snapshot.earlier
            && !reaches(pages.last().unwrap_or(&snapshot.transcript))
        {
            let page = self.earlier(cursor).await?;
            snapshot.earlier = page.cursor;
            pages.push(page.items);
        }
        if pages.is_empty() {
            return Ok(());
        }
        pages.reverse();
        let newest = std::mem::take(&mut snapshot.transcript);
        snapshot.transcript = pages.into_iter().flatten().chain(newest).collect();
        snapshot.turns = self.turns();
        Ok(())
    }

    pub async fn record(&self) -> Result<Value, String> {
        Ok(json!(self.read_whole().await?.0))
    }

    async fn read_whole(&self) -> Result<(Projection, u64), String> {
        let (_, mut whole) = subscribe(&self.client, json!({"threadId": self.id})).await?;
        let sequence = whole["snapshotSequence"].as_u64().unwrap_or_default();
        let whole = Projection::from_snapshot(whole["projection"].take());
        Ok((whole, sequence))
    }

    pub async fn statistics(&self) -> Result<crate::Statistics, String> {
        loop {
            let since = {
                let state = self.state();
                if state.edge.is_counted() {
                    return Ok(state.edge.statistics(&state.projection));
                }
                state.edge.since
            };
            let (whole, sequence) = self.read_whole().await?;
            let state = &mut *self.state();
            if state.edge.since == since {
                state.edge.count(&whole, sequence);
                return Ok(state.edge.statistics(&state.projection));
            }
        }
    }
}

impl Reads {
    fn pass(&mut self, item: &Value) {
        if !self.passed.iter().any(|known| known["id"] == item["id"]) {
            let kept = ["id", "threadId", "type", "providerThreadId", "mcpSignIn"];
            let kept = kept.map(|key| (key.to_owned(), item[key].clone()));
            self.passed.push(Value::Object(kept.into_iter().collect()));
        }
    }

    pub fn passed(&self) -> impl Iterator<Item = &Value> {
        self.passed.iter()
    }
}
