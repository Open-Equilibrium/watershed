use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use super::earlier::Edge;
use super::record::{ended, turns};
use super::requests::pending;
use super::stream::{apply, item_id, restore, snapshot};
use super::told::Told;
use super::{CommandOutputFrame, CommandOutputKind, Snapshot, State, Thread, ThreadEvent};
use super::{Projection, Turn};
use crate::backlog::{self, MOST_BYTES, backlog};
use crate::event::{AgentEvent, ItemId};
use crate::t3::{Client, Failure, Subscription, size, unfinished};
use crate::util::{json_size, lock};

const MOST_PAGES: usize = 16;
const ITEM: &str = "turn-item.updated";

#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub retry: Duration,
    pub items: usize,
    pub bytes: usize,
}

pub(crate) const LIMITS: Limits = Limits {
    retry: Duration::from_secs(15),
    items: 4_000,
    bytes: MOST_BYTES,
};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EarlierTurns {
    None,
    More,
    Loading,
    Failed,
    Full,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LinkedThreadView {
    pub title: String,
    pub snapshot: Snapshot,
    pub earlier: EarlierTurns,
    pub oldest: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LinkedThreadProblem {
    Disabled,
    UnknownLink,
    Expired,
    Rejected,
    Unreachable,
    ThreadNotFound,
    Incompatible,
    TooLarge,
    #[serde(other)]
    Unknown,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LinkedThreadFailure {
    pub problem: LinkedThreadProblem,
    pub label: Option<String>,
    pub message: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LinkedThreadFrame {
    View(Box<LinkedThreadView>),
    Title(String),
    Turns(Vec<Turn>),
    Event(ThreadEvent),
    Earlier(EarlierTurns),
    Failure(Option<LinkedThreadFailure>),
}

pub(super) type LinkedThreads =
    Arc<Mutex<HashMap<(String, String), mpsc::WeakUnboundedSender<Ask>>>>;

type Viewer = backlog::Sender<LinkedThreadFrame>;

pub(super) enum Ask {
    Follow {
        frames: Viewer,
        through: Option<String>,
    },
    Earlier,
    Item(ItemId, oneshot::Sender<Option<(Value, Value)>>),
}

pub struct LinkedThreadFrames {
    frames: backlog::Receiver<LinkedThreadFrame>,
    _asks: mpsc::UnboundedSender<Ask>,
}

impl LinkedThreadFrames {
    pub async fn recv(&mut self) -> Option<LinkedThreadFrame> {
        self.frames.recv().await
    }
}

impl Thread {
    pub fn linked_thread(
        &self,
        environment: &str,
        thread: &str,
        through: Option<String>,
    ) -> Result<LinkedThreadFrames, String> {
        self.linked_thread_within(environment, thread, through, LIMITS)
    }

    pub(crate) fn linked_thread_within(
        &self,
        environment: &str,
        thread: &str,
        through: Option<String>,
        limits: Limits,
    ) -> Result<LinkedThreadFrames, String> {
        let named = self.state().projection.subagents.iter().any(|record| {
            let child = &record["remoteChild"];
            child["environmentId"] == environment && child["threadId"] == thread
        });
        if !named {
            return Err("This thread has no such subagent on a linked host.".to_owned());
        }
        let mut read = lock(&self.linked);
        read.retain(|_, asks| asks.strong_count() > 0);
        let key = (environment.to_owned(), thread.to_owned());
        let (frames, receiver) = backlog(limits.bytes);
        let mut follow = Ask::Follow { frames, through };
        if let Some(asks) = read.get(&key).and_then(mpsc::WeakUnboundedSender::upgrade) {
            match asks.send(follow) {
                Ok(()) => {
                    return Ok(LinkedThreadFrames {
                        frames: receiver,
                        _asks: asks,
                    });
                }
                Err(unread) => follow = unread.0,
            }
        }
        let (asks, asked) = mpsc::unbounded_channel();
        let _ = asks.send(follow);
        let reader = Reader::new(self.client.clone(), environment, thread, limits);
        tokio::spawn(reader.run(asked));
        read.insert(key, asks.downgrade());
        Ok(LinkedThreadFrames {
            frames: receiver,
            _asks: asks,
        })
    }

    fn ask(&self, environment: &str, thread: &str, ask: Ask) -> Result<(), String> {
        lock(&self.linked)
            .get(&(environment.to_owned(), thread.to_owned()))
            .and_then(mpsc::WeakUnboundedSender::upgrade)
            .and_then(|asks| asks.send(ask).ok())
            .ok_or_else(|| "This subagent is not open.".to_owned())
    }

    pub fn linked_thread_earlier(&self, environment: &str, thread: &str) -> Result<(), String> {
        self.ask(environment, thread, Ask::Earlier)
    }

    pub async fn linked_command_output(
        &self,
        environment: &str,
        thread: &str,
        item: ItemId,
    ) -> Result<CommandOutputFrame, String> {
        let (reply, answer) = oneshot::channel();
        self.ask(environment, thread, Ask::Item(item, reply))?;
        let (thread, item) = answer
            .await
            .ok()
            .flatten()
            .ok_or("This command is not in the thread.")?;
        let read = self
            .client
            .call(
                "peerLinks.threadItem",
                json!({"environmentId": environment, "threadId": thread, "itemId": item}),
            )
            .await?;
        let item = &read["item"];
        if item["type"] != "command_execution" {
            return Err("Output is no longer available.".to_owned());
        }
        Ok(CommandOutputFrame {
            kind: CommandOutputKind::Replace,
            text: item["output"].as_str().unwrap_or_default().to_owned(),
            truncated: false,
            running: !ended(item),
        })
    }
}

enum Link {
    Open(Subscription),
    Waiting(Instant),
    Ended,
}

enum Step {
    Item(Option<Value>),
    Again,
}

impl Link {
    async fn step(&mut self) -> Step {
        match self {
            Self::Open(stream) => Step::Item(stream.recv().await),
            Self::Waiting(until) => {
                tokio::time::sleep_until(*until).await;
                Step::Again
            }
            Self::Ended => std::future::pending().await,
        }
    }
}

type Page = BoxFuture<'static, Result<Value, String>>;

struct Kept {
    sequence: u64,
    event: Value,
    size: usize,
}

type Updates = HashMap<String, Kept>;

struct Loading {
    answer: Page,
    kept: Updates,
}

enum News {
    Change(Vec<LinkedThreadFrame>),
    View,
}

impl News {
    const NONE: Self = Self::Change(Vec::new());
}

#[derive(Default)]
struct Window {
    read: bool,
    hash: Option<String>,
    floor: Option<u64>,
    cursor: Option<String>,
    page: Option<Loading>,
    pages: usize,
    missed: u64,
    failed: bool,
    full: bool,
}

struct Reader {
    client: Client,
    environment: String,
    thread: String,
    limits: Limits,
    link: Link,
    state: State,
    changes: backlog::Receiver<ThreadEvent>,
    viewers: Vec<Viewer>,
    behind: Vec<Viewer>,
    told: (Option<EarlierTurns>, Option<LinkedThreadFailure>),
    failure: Option<LinkedThreadFailure>,
    wanted: Vec<String>,
    records: usize,
    window: Window,
}

impl Reader {
    fn new(client: Client, environment: &str, thread: &str, limits: Limits) -> Self {
        let mut state = State::new(Projection::default(), 0);
        Self {
            client,
            environment: environment.to_owned(),
            thread: thread.to_owned(),
            limits,
            link: Link::Ended,
            changes: attended(&mut state),
            records: state.projection.weight(),
            state,
            viewers: Vec::new(),
            behind: Vec::new(),
            told: (None, None),
            failure: None,
            wanted: Vec::new(),
            window: Window::default(),
        }
    }

    async fn run(mut self, mut asks: mpsc::UnboundedReceiver<Ask>) {
        loop {
            let news = tokio::select! {
                ask = asks.recv() => match ask {
                    None => return,
                    Some(ask) => self.asked(ask).await,
                },
                step = self.link.step() => match step {
                    Step::Again => {
                        self.open().await;
                        News::NONE
                    }
                    Step::Item(Some(message)) => self.take(message),
                    Step::Item(None) => {
                        let Link::Open(stream) = &self.link else { continue };
                        let failure = stream.failure();
                        if failure == Some(Failure::ConnectionLost) {
                            return;
                        }
                        self.lose(failure_of(failure));
                        News::NONE
                    }
                },
                page = answered(&mut self.window.page) => self.turned(page),
            };
            self.tell(news);
        }
    }

    async fn asked(&mut self, ask: Ask) -> News {
        match ask {
            Ask::Follow { frames, through } => {
                let new = through.filter(|id| !self.wanted.contains(id));
                self.wanted.extend(new);
                self.recover();
                self.behind.push(frames);
                if !matches!(self.link, Link::Open(_)) {
                    self.open().await;
                }
            }
            Ask::Earlier => {
                if self.window.page.is_none() {
                    self.turn_back(Updates::new());
                }
                self.told.0 = None;
            }
            Ask::Item(item, reply) => drop(reply.send(self.command(item))),
        }
        News::NONE
    }

    async fn open(&mut self) {
        let asked = json!({
            "environmentId": self.environment,
            "threadId": self.thread,
            "ifSnapshotMatches": self.window.hash,
        });
        match self.client.stream("peerLinks.subscribeThread", asked).await {
            Ok(stream) => self.link = Link::Open(stream),
            Err(message) => self.lose(failure(LinkedThreadProblem::Unreachable, message)),
        }
    }

    fn lose(&mut self, failure: LinkedThreadFailure) {
        self.link = if failure.problem == LinkedThreadProblem::Unreachable {
            Link::Waiting(Instant::now() + self.limits.retry)
        } else {
            Link::Ended
        };
        self.failure = Some(failure);
    }

    fn tell(&mut self, mut news: News) {
        if self.make_room() {
            news = News::View;
        }
        if !self.fits(0, 0) {
            self.release();
            news = News::NONE;
        }
        #[cfg(test)]
        self.check();
        let earlier = self.earlier();
        let frames = match news {
            News::View => self.whole(),
            News::Change(mut frames) => {
                if self.told.0 != Some(earlier) {
                    frames.push(LinkedThreadFrame::Earlier(earlier));
                }
                if self.told.1 != self.failure {
                    frames.push(LinkedThreadFrame::Failure(self.failure.clone()));
                }
                frames
            }
        };
        self.told = (Some(earlier), self.failure.clone());
        let frames: Vec<_> = frames
            .into_iter()
            .map(|frame| {
                let bytes = json_size(&frame);
                (frame, bytes)
            })
            .collect();
        self.viewers.retain(|viewer| !viewer.is_closed());
        let slow = self
            .viewers
            .extract_if(.., |viewer| !viewer.send_all(&frames));
        self.behind.extend(slow);
        if !self.behind.is_empty() {
            let whole = self.whole().into_iter().map(|frame| (frame, 0));
            let whole: Vec<_> = whole.collect();
            for viewer in &self.behind {
                viewer.clear();
                viewer.send_all(&whole);
            }
            self.viewers.append(&mut self.behind);
        }
    }

    fn whole(&mut self) -> Vec<LinkedThreadFrame> {
        let mut frames = Vec::new();
        if self.window.read {
            frames.push(LinkedThreadFrame::View(Box::new(LinkedThreadView {
                title: self.title(),
                snapshot: snapshot(&mut self.state),
                earlier: self.earlier(),
                oldest: self.oldest(),
            })));
        } else if self.window.full {
            frames.push(LinkedThreadFrame::Earlier(self.earlier()));
        }
        if self.failure.is_some() {
            frames.push(LinkedThreadFrame::Failure(self.failure.clone()));
        }
        frames
    }

    fn title(&self) -> String {
        text_at(&self.state.projection.thread, "title").unwrap_or_default()
    }

    fn earlier(&self) -> EarlierTurns {
        if self.window.page.is_some() {
            EarlierTurns::Loading
        } else if self.window.full {
            EarlierTurns::Full
        } else if self.window.failed {
            EarlierTurns::Failed
        } else if self.window.cursor.is_some() {
            EarlierTurns::More
        } else {
            EarlierTurns::None
        }
    }

    fn take(&mut self, mut message: Value) -> News {
        self.failure = None;
        match message["kind"].as_str() {
            Some("snapshot") => self.restore(&mut message),
            Some("event") => self.event(&mut message),
            _ => News::NONE,
        }
    }

    fn restore(&mut self, message: &mut Value) -> News {
        restore(&mut self.state, message, Value::Null);
        self.state.edge = Edge::default();
        self.state.projection.arrange();
        self.changes = attended(&mut self.state);
        let partial = message["hasMoreHistory"] == true || message["historyCursor"].is_string();
        let latest = message["latestLocalTurnOrdinal"].as_u64();
        self.window = Window {
            read: true,
            hash: text_at(message, "snapshotHash"),
            cursor: next_cursor(message, "historyCursor"),
            floor: lowest(self.state.projection.turn_items.iter())
                .or(latest.map(|latest| latest + 1))
                .filter(|_| partial),
            missed: self.state.sequence,
            ..Window::default()
        };
        self.count();
        self.make_room();
        self.recover();
        News::View
    }

    fn event(&mut self, message: &mut Value) -> News {
        let sequence = message["sequence"].as_u64().unwrap_or_default();
        if sequence <= self.state.sequence {
            return News::NONE;
        }
        self.window.hash = None;
        let event = &message["event"];
        let kind = text_at(event, "type").unwrap_or_default();
        let id = event["payload"]["id"].clone();
        let name = id.as_str().unwrap_or_default();
        let unloaded = self.unloaded(event);
        if unloaded || self.state.projection.read_at(&kind, &id) >= Some(sequence) {
            self.state.sequence = sequence;
            match &mut self.window.page {
                Some(page) if unloaded => {
                    let event = message["event"].take();
                    let size = size(&event);
                    page.kept.insert(
                        name.to_owned(),
                        Kept {
                            sequence,
                            event,
                            size,
                        },
                    );
                }
                None if unloaded => self.window.missed = sequence,
                _ => {}
            }
            return News::NONE;
        }
        let own = &self.state.projection.turn_items;
        let is_new = kind == ITEM && !own.iter().any(|held| held["id"] == id);
        let before = self.state.projection.weight_at(&kind, &id);
        apply(&mut self.state, message);
        self.records = self.records + self.state.projection.weight_at(&kind, &id) - before;
        let mut moved = false;
        if kind == ITEM {
            if let Some(page) = &mut self.window.page {
                page.kept.remove(name);
            }
            item_id(&mut self.state.items, self.state.forgotten, &id);
            let projection = &mut self.state.projection;
            let is_last = projection.turn_items.last().map(|last| &last["id"]) == Some(&id);
            moved = projection.arrange() || is_new && !is_last;
        }
        self.changed(moved)
    }

    fn changed(&mut self, mut moved: bool) -> News {
        let (mut frames, mut turned) = (Vec::new(), false);
        while let Some(change) = self.changes.try_recv() {
            match change.event {
                AgentEvent::RolledBack => moved = true,
                AgentEvent::TurnStarted { .. }
                | AgentEvent::TurnCompleted { .. }
                | AgentEvent::TurnAborted { .. }
                | AgentEvent::TurnsChanged { .. } => turned = true,
                AgentEvent::ThreadChanged => frames.push(LinkedThreadFrame::Title(self.title())),
                _ => frames.push(LinkedThreadFrame::Event(change)),
            }
        }
        if moved {
            return News::View;
        }
        if turned {
            frames.push(LinkedThreadFrame::Turns(turns(&self.state.projection)));
        }
        News::Change(frames)
    }

    fn unloaded(&self, event: &Value) -> bool {
        let (Some(floor), Some(ordinal)) = (self.window.floor, item_ordinal(event)) else {
            return false;
        };
        let (projection, item) = (&self.state.projection, &event["payload"]);
        let mut own = projection.turn_items.iter();
        ordinal < floor
            && (self.window.full || !projection.run(&item["runId"]).is_some_and(unfinished))
            && !own.any(|held| held["id"] == item["id"])
    }

    fn count(&mut self) {
        let state = &mut self.state;
        for item in state.projection.items() {
            item_id(&mut state.items, state.forgotten, &item["id"]);
        }
        self.records = state.projection.weight();
    }

    fn held(&self) -> (usize, usize) {
        let kept = self.window.page.as_ref().map(|page| weight_of(&page.kept));
        let (updates, late) = kept.unwrap_or_default();
        let names = self.state.items.keys().chain(self.texts());
        (
            self.state.projection.items().count() + updates,
            self.records + late + names.map(String::len).sum::<usize>(),
        )
    }

    fn texts(&self) -> impl Iterator<Item = &String> {
        self.wanted
            .iter()
            .chain(&self.window.cursor)
            .chain(&self.window.hash)
    }

    fn fits(&self, items: usize, bytes: usize) -> bool {
        let held = self.held();
        self.state.items.len() <= 2 * self.limits.items
            && held.0 + items <= self.limits.items
            && held.1 + bytes <= self.limits.bytes
    }

    #[cfg(test)]
    fn check(&self) {
        let named = self.state.items.keys().chain(self.texts());
        let kept = self.window.page.iter().flat_map(|page| &page.kept);
        let kept = kept.map(|(id, kept)| id.len() + kept.event.to_string().len());
        let bytes = self.state.projection.weight()
            + named.map(String::len).sum::<usize>()
            + kept.sum::<usize>();
        assert_eq!(self.held().1, bytes, "the account is not what is held");
        assert!(self.fits(0, 0), "more is held than fits");
    }

    fn make_room(&mut self) -> bool {
        if self.fits(0, 0) {
            return false;
        }
        self.forget();
        if !self.fits(0, 0)
            && let Some(page) = self.window.page.take()
        {
            self.window.failed = true;
            self.miss(page.kept);
        }
        if self.fits(0, 0) {
            return false;
        }
        let projection = &self.state.projection;
        let open: HashSet<String> = projection
            .turn_items
            .iter()
            .filter(|item| pending(projection, item).is_some())
            .filter_map(|item| text_at(item, "id"))
            .collect();
        let stays = projection.fixed_weight() + self.texts().map(String::len).sum::<usize>();
        let room = self.limits.bytes.saturating_sub(stays) / 4 * 3;
        let items = self.limits.items / 4 * 3;
        let edge = self.state.projection.keep_newest(items, room, &open);
        self.window.floor = edge.or(self.window.floor);
        self.window.full = true;
        self.forget();
        self.count();
        self.settle();
        true
    }

    fn forget(&mut self) {
        let State {
            projection, items, ..
        } = &mut self.state;
        let known = items.len();
        let held: HashSet<&str> = projection
            .items()
            .filter_map(|item| item["id"].as_str())
            .collect();
        items.retain(|id, _| held.contains(id.as_str()));
        self.state.forgotten += (known - items.len()) as u64;
    }

    fn release(&mut self) {
        let mut state = State::new(Projection::default(), 0);
        state.forgotten = self.state.forgotten + self.state.items.len() as u64;
        self.changes = attended(&mut state);
        self.state = state;
        self.count();
        self.window = Window {
            full: true,
            ..Window::default()
        };
        self.lose(failure(
            LinkedThreadProblem::TooLarge,
            "This thread is too large to read here.".to_owned(),
        ));
    }

    fn holds(&self, id: &str) -> bool {
        self.state.projection.items().any(|item| item["id"] == id)
    }

    fn missing(&self) -> Option<&String> {
        self.wanted.iter().find(|id| !self.holds(id))
    }

    fn oldest(&self) -> Option<String> {
        self.missing().cloned().or_else(|| {
            let mut held = self.state.projection.items();
            held.find_map(|item| text_at(item, "id").filter(|id| self.wanted.contains(id)))
        })
    }

    fn recover(&mut self) {
        let idle = self.window.read && self.window.page.is_none();
        if idle && self.missing().is_some() && !self.turn_back(Updates::new()) {
            self.settle();
        }
    }

    fn settle(&mut self) {
        let mut held = self.state.projection.items();
        let first = held.find_map(|item| text_at(item, "id"));
        self.wanted = first.into_iter().collect();
    }

    fn miss(&mut self, updates: Updates) {
        let newest = updates.values().map(|kept| kept.sequence).max();
        self.window.missed = self.window.missed.max(newest.unwrap_or_default());
    }

    fn turn_back(&mut self, kept: Updates) -> bool {
        let Some(cursor) = self.window.cursor.as_ref().filter(|_| !self.window.full) else {
            self.miss(kept);
            return false;
        };
        let asked = json!({
            "environmentId": self.environment,
            "threadId": self.thread,
            "cursor": cursor,
        });
        let client = self.client.clone();
        let answer = async move { client.call("peerLinks.threadHistoryPage", asked).await };
        self.window.page = Some(Loading {
            answer: answer.boxed(),
            kept,
        });
        self.window.failed = false;
        true
    }

    fn turned(&mut self, page: Result<Value, String>) -> News {
        let loading = self.window.page.take();
        let mut kept = loading.map(|page| page.kept).unwrap_or_default();
        let read = page.ok().filter(|page| {
            page["snapshotSequence"].as_u64() >= Some(self.window.missed)
                && !(page["hasMoreHistory"] == true
                    && page["nextCursor"].as_str() == self.window.cursor.as_deref())
        });
        let Some(mut page) = read else {
            self.window.failed = true;
            self.miss(kept);
            return News::NONE;
        };
        let sequence = page["snapshotSequence"].as_u64().unwrap_or_default();
        let covered = kept.extract_if(|_, update| update.sequence <= sequence);
        self.miss(covered.collect());
        let next = next_cursor(&page, "nextCursor");
        let rows = page["items"].as_array().map_or(&[][..], Vec::as_slice);
        let unmet = page["detached"] != true
            && (page["hasEarlierUserMessage"] == true || !rows.iter().any(opens_a_turn));
        let own = rows.iter().filter(|row| row["visibility"] == "local");
        let floor = lowest(own.map(|row| &row["item"]))
            .into_iter()
            .chain(self.window.floor)
            .min()
            .filter(|_| next.is_some());
        let mut older = self.state.projection.older(&mut page, sequence);
        let loaded = kept.extract_if(|_, update| item_ordinal(&update.event) >= floor);
        for (_, update) in loaded {
            older.apply(update.event);
        }
        let ids = older.items().filter_map(|item| item["id"].as_str());
        let ids: usize = ids.map(str::len).sum();
        let (waiting, late) = weight_of(&kept);
        let (items, bytes) = (older.items().count() + waiting, older.weight() + ids + late);
        if !self.fits(items, bytes) {
            self.forget();
        }
        if self.fits(items, bytes) {
            self.state.projection.prepend(older);
            (self.window.cursor, self.window.floor) = (next, floor);
            self.window.pages += 1;
            self.window.full = self.window.pages == MOST_PAGES && self.window.cursor.is_some();
            if self.missing().is_some() || unmet {
                self.turn_back(kept);
            } else {
                self.miss(kept);
            }
        } else {
            self.window.full = true;
        }
        if self.window.page.is_none() {
            self.settle();
        }
        self.count();
        News::View
    }

    fn command(&self, item: ItemId) -> Option<(Value, Value)> {
        let mut known = self.state.items.iter();
        let id = known.find_map(|(id, known)| (*known == item).then_some(id))?;
        let mut held = self.state.projection.items();
        held.find(|record| record["type"] == "command_execution" && record["id"] == id.as_str())
            .map(|record| (record["threadId"].clone(), record["id"].clone()))
    }
}

async fn answered(page: &mut Option<Loading>) -> Result<Value, String> {
    match page {
        Some(page) => (&mut page.answer).await,
        None => std::future::pending().await,
    }
}

fn weight_of(updates: &Updates) -> (usize, usize) {
    let sizes = updates.iter().map(|(id, kept)| id.len() + kept.size);
    (updates.len(), sizes.sum())
}

fn lowest<'a>(items: impl Iterator<Item = &'a Value>) -> Option<u64> {
    items.filter_map(|item| item["ordinal"].as_u64()).min()
}

fn attended(state: &mut State) -> backlog::Receiver<ThreadEvent> {
    let (changes, receiver) = backlog(usize::MAX);
    state.subscribers = vec![changes];
    state.told = Some(Told::new(turns(&state.projection), 0));
    receiver
}

fn text_at(value: &Value, key: &str) -> Option<String> {
    value[key].as_str().map(str::to_owned)
}

fn next_cursor(message: &Value, key: &str) -> Option<String> {
    (message["hasMoreHistory"] == true)
        .then(|| text_at(message, key))
        .flatten()
}

fn item_ordinal(event: &Value) -> Option<u64> {
    (event["type"] == ITEM)
        .then(|| event["payload"]["ordinal"].as_u64())
        .flatten()
}

fn opens_a_turn(row: &Value) -> bool {
    let item = &row["item"];
    let steers = matches!(
        item["inputIntent"].as_str(),
        Some("steer" | "promoted_queued_to_steer")
    );
    item["type"] == "notification"
        || item["type"] == "user_message" && (!steers || item["createdBy"] == "user")
}

fn failure(problem: LinkedThreadProblem, message: String) -> LinkedThreadFailure {
    LinkedThreadFailure {
        problem,
        label: None,
        message,
    }
}

fn failure_of(told: Option<Failure>) -> LinkedThreadFailure {
    let Some(Failure::Refused(message, error)) = told else {
        return failure(LinkedThreadProblem::Unreachable, String::new());
    };
    let problem = (error["_tag"] == "PeerLinkThreadReadError")
        .then(|| serde_json::from_value(error["reason"].clone()).ok())
        .flatten()
        .unwrap_or(LinkedThreadProblem::Unknown);
    LinkedThreadFailure {
        label: text_at(&error, "label"),
        ..failure(problem, message)
    }
}
