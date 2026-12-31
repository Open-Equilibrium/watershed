use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use serde_json::{Value, json};

use super::record::{
    at, attached, describe, duration, ended, mcp_sign_in, status_of, text_of, turn_of,
};
use super::setup::stopped_setup;
use super::stream::{chat_item, is_known, item_id, place_of, remembered, snapshot, tell_now};
use super::{ChatItem, Snapshot, State, Thread, subscribe};
use crate::event::AgentEvent;
use crate::statistics::Work;
use crate::t3::{Client, Projection, grown, items_of};
use crate::util::Pause;
use crate::util::lock;

pub(super) const ITEM: &str = "turn-item.updated";
const MOST_READS: usize = 5;
const CATCH_UP: std::time::Duration = std::time::Duration::from_secs(1);
const UNSETTLED: &str = "The thread changed too often while it was read. Try again.";
const MOST_UNHELD: usize = 4096;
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
    pub from: Option<Reach>,
    pub start: Option<u64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    #[default]
    Window,
    Place(u64),
    Item(String),
    Start,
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
    recalled: Option<u64>,
}

struct Counted {
    sequence: u64,
    runs: HashMap<String, Work>,
}

#[derive(Default)]
pub(super) struct Reads {
    running: usize,
    late: HashMap<String, (u64, Value)>,
    pub unheld: Vec<(u64, Value)>,
    passed: HashMap<String, Value>,
    starts: HashMap<String, Start>,
}

#[derive(Clone, Copy)]
struct Start {
    place: u64,
    turn: u64,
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

fn is_open(item: &Value) -> bool {
    item["inherited"] != true && (item["secretStatus"] == "pending" || !ended(item))
}

impl Edge {
    pub fn of(snapshot: &Value) -> Self {
        let cursor = snapshot["historyCursor"].as_str();
        let Some(cursor) = cursor.filter(|_| snapshot["hasMoreHistory"] == true) else {
            return Self::default();
        };
        let rows = crate::t3::answer::each(&snapshot["projection"]["visibleTurnItems"]);
        let own = rows.filter(|row| row["visibility"] == "local");
        let lowest = own.filter_map(|row| ordinal(&row["item"])).min();
        let after = snapshot["latestLocalTurnOrdinal"].as_u64();
        let floor = lowest.or(after.map(|latest| latest + 1));
        let sequence = snapshot["snapshotSequence"].as_u64().unwrap_or_default();
        let held = crate::t3::answer::each(&snapshot["projection"]["turnItems"]);
        let held: HashSet<_> = held.filter_map(|item| item["id"].as_str()).collect();
        let nodes = crate::t3::answer::each(&snapshot["projection"]["nodes"]);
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
            recalled: None,
        }
    }

    pub fn start(&self) -> Option<u64> {
        self.cursor.is_some().then_some(self.floor)
    }

    fn is_recalled(&self) -> bool {
        self.recalled.is_some() || self.cursor.is_none()
    }

    fn is_counted(&self) -> bool {
        let counted = self.work.as_ref().map(|work| work.sequence);
        self.cursor.is_none() || counted >= Some(self.missed)
    }

    fn count(&mut self, whole: &Projection, sequence: u64) {
        let counted = self.work.as_ref().map(|work| work.sequence);
        if counted >= Some(sequence) {
            return;
        }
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
    if is_known(state, &item["id"], sequence) {
        return Some(Vec::new());
    }
    let mut held = state.projection.turn_items.iter();
    if let Some(held) = held.find(|held| held["id"] == item["id"]) {
        let (held, told) = (text_of(held), text_of(item));
        let is_older = is_open(item) && told.len() < held.len() && held.starts_with(&*told);
        return is_older.then(Vec::new);
    }
    let id = item["id"].as_str()?;
    if is_open(item) {
        if !state.items.contains_key(id) && place >= state.edge.passed {
            return None;
        }
        remembered(state, vec![item.clone()], None);
        return Some(Vec::new());
    }
    state.reads.keep(item, sequence);
    Some(news(state, item))
}

pub(super) fn news(state: &mut State, item: &Value) -> Vec<AgentEvent> {
    let new = !state
        .items
        .contains_key(item["id"].as_str().unwrap_or_default());
    if new && ordinal(item) < Some(state.edge.passed) || !state.projection.visible(item) {
        return Vec::new();
    }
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
            place: place_of(item),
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
    } else if new && !text_of(item).is_empty() {
        let delta = text_of(item).into_owned();
        events.push(AgentEvent::ContentDelta { item: id, delta });
    }
    events
}

pub(super) fn cursor_of(read: &Value, key: &str) -> Result<Option<String>, String> {
    if read["hasMoreHistory"] != true {
        return Ok(None);
    }
    let cursor = read[key].as_str().map(str::to_owned);
    let cursor = cursor.ok_or("T3 names no cursor for the rest of a thread.")?;
    Ok(Some(cursor))
}

#[derive(Default)]
struct Trail {
    read: usize,
    marked: String,
}

impl Trail {
    fn goes_on(&mut self, cursor: &str) -> Result<(), String> {
        if self.marked == cursor {
            return Err("T3 sent the same page of a thread again.".to_owned());
        }
        self.read += 1;
        if self.read.is_power_of_two() {
            cursor.clone_into(&mut self.marked);
        }
        Ok(())
    }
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
    let next = cursor_of(&read, "nextCursor")?;
    if next.as_deref() == Some(cursor) {
        return Err("T3 sent the same page of a thread again.".to_owned());
    }
    Ok(Page {
        sequence: sequence.unwrap_or_default(),
        items: items_of(rows),
        cursor: next,
    })
}

fn say<'a>(projection: &mut Projection, items: impl Iterator<Item = &'a Value>) {
    let prompts = items.filter(|item| item["type"] == "user_message");
    let said = prompts.filter_map(|item| {
        let id = item["messageId"].as_str()?.to_owned();
        Some((id, item["text"].as_str()?.to_owned()))
    });
    projection.say(said);
}

fn grows(delta: &Value) -> &Value {
    match &delta["mirrorItemId"] {
        Value::Null => &delta["id"],
        mirror => mirror,
    }
}

pub(super) fn keep_unheld(state: &mut State, delta: &Value, sequence: u64) -> bool {
    let mut held = state.projection.turn_items.iter();
    let item = grows(delta);
    if held.any(|held| held["id"] == *item) {
        return false;
    }
    if state.edge.recalled >= Some(sequence) {
        return true;
    }
    if state.edge.is_recalled() || state.reads.unheld.len() == MOST_UNHELD {
        return false;
    }
    state.reads.unheld.push((sequence, delta.clone()));
    true
}

fn grow(item: &mut Value, unheld: &[(u64, Value)], sequence: Option<u64>) {
    for (told, delta) in unheld {
        if Some(*told) > sequence
            && *grows(delta) == item["id"]
            && let Some(more) = grown(item, delta, &delta["occurredAt"])
        {
            *item = more;
        }
    }
}

fn hold(state: &mut State, mut items: Vec<Value>, sequence: Option<u64>) {
    let newer = |item: &Value| {
        let late = state
            .reads
            .late
            .get(item["id"].as_str().unwrap_or_default());
        late.filter(|(late, _)| Some(*late) > sequence)
    };
    let shown = items
        .iter()
        .map(|item| newer(item).map_or(item, |(_, late)| late));
    say(&mut state.projection, shown);
    if let Some(sequence) = sequence {
        state.reads.keep_ended(&items, sequence);
    }
    for item in items.iter_mut().filter(|item| is_open(item)) {
        grow(item, &state.reads.unheld, sequence);
    }
    let held = held(&state.projection);
    let late = |id: &str| state.reads.late.get(id).map(|(sequence, _)| *sequence);
    items.retain(|item| {
        let id = item["id"].as_str().unwrap_or_default();
        is_open(item)
            && !state.is_to_come(item)
            && !held.contains_key(id)
            && late(id).is_none_or(|late| Some(late) <= sequence)
    });
    remembered(state, items, sequence);
}

fn held(projection: &Projection) -> HashMap<&str, &Value> {
    let items = projection.turn_items.iter();
    items
        .filter_map(|item| Some((item["id"].as_str()?, item)))
        .collect()
}

async fn recall(client: &Client, thread: &str, state: &Mutex<State>) -> Result<(), String> {
    let _reading = Reading::start(state);
    let (since, mut cursor, mut running) = {
        let edge = &lock(state).edge;
        (edge.since, edge.cursor.clone(), edge.running.clone())
    };
    let hold = |items, sequence| {
        let state = &mut *lock(state);
        let is_current = state.edge.since == since;
        if is_current {
            hold(state, items, sequence);
        }
        is_current
    };
    let mut trail = Trail::default();
    let mut read = since;
    while let Some(from) = cursor {
        trail.goes_on(&from)?;
        let page = page(client, thread, &from, Some("conversation")).await?;
        if page.sequence < since {
            return Err(UNSETTLED.to_owned());
        }
        cursor = page.cursor;
        read = read.max(page.sequence);
        if !hold(page.items, Some(page.sequence)) {
            return Ok(());
        }
        for item in std::mem::take(&mut running) {
            let asked = json!({"threadId": thread, "itemId": item});
            let mut read = client.call("orchestration.getTurnItem", asked).await?;
            if read["item"].is_object() && !hold(vec![read["item"].take()], None) {
                return Ok(());
            }
        }
    }
    let state = &mut *lock(state);
    if state.edge.since == since {
        state.edge.recalled = state.edge.recalled.max(Some(read));
        state.reads.unheld.clear();
    }
    Ok(())
}

pub(super) async fn recalled(client: &Client, thread: &str, state: &Mutex<State>) {
    let mut pause = Pause::default();
    while recall(client, thread, state).await.is_err() {
        pause.wait().await;
    }
}

impl Thread {
    #[cfg(test)]
    pub(crate) fn is_recalled(&self) -> bool {
        self.state().edge.is_recalled()
    }

    pub async fn turns(&self) -> Result<Vec<super::Turn>, String> {
        loop {
            {
                let state = self.state();
                if state.edge.is_recalled() {
                    return Ok(super::record::turns(&state.projection));
                }
            }
            recall(&self.client, &self.id, &self.state).await?;
        }
    }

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

    pub(crate) async fn earlier(&self, cursor: &str) -> Result<(EarlierItems, u64), String> {
        let _reading = Reading::start(&self.state);
        for _ in 0..MOST_READS {
            let page = page(&self.client, &self.id, cursor, None).await?;
            self.catch_up(&[&page]).await;
            let state = &mut *self.state();
            if page.sequence >= state.edge.since {
                return Ok(lay(state, cursor, page));
            }
        }
        Err(UNSETTLED.to_owned())
    }

    pub(super) async fn read_through<T>(
        &self,
        reach: &Reach,
        done: impl FnOnce(&mut State, Snapshot) -> T,
    ) -> Result<T, String> {
        let _reading = Reading::start(&self.state);
        for _ in 0..MOST_READS {
            let (since, mut cursor, mut reached) = {
                let state = self.state();
                let (since, cursor) = (state.edge.since, state.edge.cursor.clone());
                (since, cursor, state.shows(reach))
            };
            let mut pages = Vec::new();
            let mut trail = Trail::default();
            while let Some(from) = cursor.take_if(|_| !reached) {
                trail.goes_on(&from)?;
                let page = page(&self.client, &self.id, &from, None).await?;
                reached = page.items.iter().any(|item| is_at(reach, item));
                cursor.clone_from(&page.cursor);
                pages.push((from, page));
            }
            self.catch_up(&pages.iter().map(|(_, page)| page).collect::<Vec<_>>())
                .await;
            let state = &mut *self.state();
            if state.edge.since != since || pages.iter().any(|(_, page)| page.sequence < since) {
                continue;
            }
            let pages = pages.into_iter();
            let pages: Vec<_> = pages
                .map(|(from, page)| lay(state, &from, page).0)
                .collect();
            let mut whole = snapshot(state);
            if let Some(last) = pages.last() {
                whole.start = last.start;
            }
            let pages = pages.into_iter().map(|page| page.items);
            let newest = std::mem::take(&mut whole.transcript);
            whole.transcript = pages.rev().flatten().chain(newest).collect();
            whole.earlier = cursor;
            return Ok(done(state, whole));
        }
        Err(UNSETTLED.to_owned())
    }

    async fn catch_up(&self, pages: &[&Page]) {
        let moved = self.state().moved.clone();
        let is_ahead = || {
            let state = self.state();
            let mut rows = pages.iter().flat_map(|page| &page.items);
            rows.any(|item| state.is_to_come(item))
        };
        let caught_up = async {
            loop {
                let next = moved.notified();
                tokio::pin!(next);
                next.as_mut().enable();
                if !is_ahead() {
                    return;
                }
                next.await;
            }
        };
        let _ = tokio::time::timeout(CATCH_UP, caught_up).await;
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
        let asked = self.state().edge.missed;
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
            if state.edge.since == since && sequence >= asked {
                state.edge.count(&whole, sequence);
                return Ok(state.edge.statistics(&state.projection));
            }
        }
    }
}

impl State {
    fn is_to_come(&self, item: &Value) -> bool {
        let id = item["id"].as_str().unwrap_or_default();
        is_own(item)
            && ordinal(item) >= Some(self.edge.passed)
            && !self.items.contains_key(id)
            && self.projection.visible(item)
            && describe(item).is_some()
    }

    fn shows(&self, reach: &Reach) -> bool {
        match reach {
            Reach::Window => true,
            Reach::Place(place) => self.edge.start() <= Some(*place),
            _ => self
                .projection
                .inherited
                .iter()
                .any(|item| is_at(reach, item)),
        }
    }

    fn start_of(&self, cursor: &str) -> Option<Start> {
        if self.edge.cursor.as_deref() != Some(cursor) {
            return self.reads.starts.get(cursor).copied();
        }
        let own = self.projection.turn_items.iter();
        let own = own.filter(|item| !self.edge.is_above(item) && self.projection.visible(item));
        let shown = self.projection.inherited.iter().chain(own);
        let turns = shown.map(|item| turn_of(&self.projection, item).0);
        Some(Start {
            place: self.edge.floor,
            turn: turns.min().unwrap_or(u64::MAX),
        })
    }
}

fn is_at(reach: &Reach, item: &Value) -> bool {
    match reach {
        Reach::Window => true,
        Reach::Place(place) => !is_own(item) || ordinal(item) <= Some(*place),
        Reach::Item(id) => item["id"].as_str() == Some(id),
        Reach::Start => false,
    }
}

fn reach_of(item: &Value) -> Option<Reach> {
    if is_own(item) {
        return ordinal(item).map(Reach::Place);
    }
    item["id"].as_str().map(|id| Reach::Item(id.to_owned()))
}

fn is_own(item: &Value) -> bool {
    item["inherited"] != true
}

fn lay(state: &mut State, cursor: &str, page: Page) -> (EarlierItems, u64) {
    let Page {
        sequence,
        items: mut rows,
        cursor: next,
    } = page;
    let from = rows.first().and_then(reach_of);
    let places = || rows.iter().filter(|item| is_own(item)).filter_map(ordinal);
    let start = state.start_of(cursor).unwrap_or(Start {
        place: places().max().map_or(0, |place| place + 1),
        turn: 0,
    });
    let bottom = match next {
        Some(_) => places().min().unwrap_or(start.place),
        None => 0,
    };

    let held = held(&state.projection);
    let late = &state.reads.late;
    let late = late.iter().filter(|(_, (late, _))| *late > sequence);
    let mut newer: HashMap<&str, &Value> = late.map(|(id, (_, item))| (&**id, item)).collect();
    newer.extend(held);
    let mut open = Vec::new();
    for item in rows.iter_mut().filter(|item| is_own(item)) {
        if is_open(item) {
            grow(item, &state.reads.unheld, Some(sequence));
        }
        let id = item["id"].as_str().unwrap_or_default();
        if let Some(newer) = newer.remove(id) {
            *item = newer.clone();
        } else if is_open(item) || stopped_setup(item) {
            open.push(item.clone());
        }
    }
    let within =
        |item: &&Value| ordinal(item).is_some_and(|place| (bottom..start.place).contains(&place));
    for item in newer.into_values().filter(within) {
        let mut others = rows.iter();
        let after = others.position(|other| is_own(other) && ordinal(other) > ordinal(item));
        rows.insert(after.unwrap_or(rows.len()), item.clone());
    }
    say(&mut state.projection, rows.iter());
    state.reads.keep_ended(&rows, sequence);
    remembered(state, open, Some(sequence));
    let is_new = |item: &&Value| {
        let id = item["id"].as_str().unwrap_or_default();
        is_own(item) && !state.items.contains_key(id)
    };
    let new: Vec<_> = rows.iter().filter(is_new).cloned().collect();
    let new = new.iter().flat_map(|item| news(state, item)).collect();
    tell_now(state, new);

    if start.place >= state.edge.passed {
        state.edge.passed = state.edge.passed.min(bottom);
    }
    state.reads.pass(&rows);
    let shown = rows.iter();
    let shown = shown.filter(|item| !is_own(item) || state.projection.visible(item));
    let items: Vec<_> = shown
        .filter_map(|item| chat_item(&state.projection, &mut state.items, state.forgotten, item))
        .collect();
    if let Some(next) = &next {
        let turns = items.iter().map(|item| item.turn.0);
        let turn = turns.fold(start.turn, u64::min);
        let start = Start {
            place: bottom,
            turn,
        };
        state.reads.starts.insert(next.clone(), start);
    }
    let page = EarlierItems {
        items,
        start: next.is_some().then_some(bottom),
        cursor: next,
        sequence: state.clock,
        from,
    };
    (page, start.turn)
}

impl Reads {
    fn keep_ended(&mut self, rows: &[Value], sequence: u64) {
        if self.running > 1 {
            let ended = rows.iter().filter(|item| is_own(item) && !is_open(item));
            ended.for_each(|item| self.keep(item, sequence));
        }
    }

    fn keep(&mut self, item: &Value, sequence: u64) {
        let id = item["id"].as_str().unwrap_or_default();
        let known = self.late.get(id).map(|(known, _)| *known);
        if self.running > 0 && known < Some(sequence) {
            self.late.insert(id.to_owned(), (sequence, item.clone()));
        }
    }

    fn pass(&mut self, items: &[Value]) {
        for item in items {
            if item["type"] == "command_execution" || mcp_sign_in(item).is_some() {
                let kept = [
                    "id",
                    "threadId",
                    "type",
                    "providerThreadId",
                    "mcpSignIn",
                    "ordinal",
                    "inherited",
                ];
                let kept = kept.map(|key| (key.to_owned(), item[key].clone()));
                let id = item["id"].as_str().unwrap_or_default().to_owned();
                self.passed
                    .insert(id, Value::Object(kept.into_iter().collect()));
            }
        }
    }

    pub fn passed(&self) -> impl Iterator<Item = &Value> {
        self.passed.values()
    }
}
