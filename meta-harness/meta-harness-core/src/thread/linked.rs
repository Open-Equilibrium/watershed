use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use super::record::{ended, turns};
use super::requests::pending;
use super::stream::{apply, restore, snapshot};
use super::{BACKLOG, CommandOutputFrame, CommandOutputKind, Snapshot, State, Thread, ThreadEvent};
use super::{Projection, Turn};
use crate::event::{AgentEvent, ItemId};
use crate::t3::{Client, Failure, Subscription, size, unfinished};
use crate::util::lock;

const RETRY: Duration = Duration::from_secs(15);
const MOST_PAGES: usize = 16;
const MOST_ITEMS: usize = 4_000;
const MOST_BYTES: usize = 8 * 1024 * 1024;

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

pub(super) enum Ask {
    Follow {
        frames: mpsc::Sender<LinkedThreadFrame>,
        through: Option<String>,
    },
    Earlier,
    Item(ItemId, oneshot::Sender<Option<(Value, Value)>>),
}

pub struct LinkedThreadFrames {
    frames: mpsc::Receiver<LinkedThreadFrame>,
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
        self.linked_thread_retrying(environment, thread, through, RETRY)
    }

    pub(crate) fn linked_thread_retrying(
        &self,
        environment: &str,
        thread: &str,
        through: Option<String>,
        retry: Duration,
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
        let (frames, receiver) = mpsc::channel(BACKLOG);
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
        let reader = Reader::new(self.client.clone(), environment, thread, retry);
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

struct Late {
    sequence: u64,
    event: Value,
    size: usize,
}

struct Reader {
    client: Client,
    environment: String,
    thread: String,
    retry: Duration,
    state: State,
    changes: mpsc::Receiver<ThreadEvent>,
    viewers: Vec<mpsc::Sender<LinkedThreadFrame>>,
    read: bool,
    since: u64,
    latest: Option<u64>,
    partial: bool,
    cursor: Option<String>,
    page: Option<Page>,
    late: HashMap<String, Late>,
    pages: usize,
    bytes: usize,
    full: bool,
    edge: Option<u64>,
    earlier: EarlierTurns,
    wanted: Vec<String>,
    hash: Option<String>,
    failure: Option<LinkedThreadFailure>,
}

impl Reader {
    fn new(client: Client, environment: &str, thread: &str, retry: Duration) -> Self {
        let mut state = State::new(Projection::default(), 0);
        let changes = attended(&mut state);
        Self {
            client,
            environment: environment.to_owned(),
            thread: thread.to_owned(),
            retry,
            state,
            changes,
            viewers: Vec::new(),
            read: false,
            since: 0,
            latest: None,
            partial: false,
            cursor: None,
            page: None,
            late: HashMap::new(),
            pages: 0,
            bytes: 0,
            full: false,
            edge: None,
            earlier: EarlierTurns::None,
            wanted: Vec::new(),
            hash: None,
            failure: None,
        }
    }

    async fn run(mut self, mut asks: mpsc::UnboundedReceiver<Ask>) {
        let mut link = Link::Ended;
        loop {
            tokio::select! {
                ask = asks.recv() => match ask {
                    None => return,
                    Some(Ask::Follow { frames, through }) => {
                        self.reach(through);
                        self.meet(frames);
                        if !matches!(link, Link::Open(_)) {
                            link = self.open().await;
                        }
                    }
                    Some(Ask::Earlier) => {
                        if self.page.is_none() {
                            self.turn_back();
                            self.tell(&LinkedThreadFrame::Earlier(self.earlier));
                        }
                    }
                    Some(Ask::Item(item, reply)) => drop(reply.send(self.command(item))),
                },
                step = link.step() => match step {
                    Step::Again => link = self.open().await,
                    Step::Item(Some(message)) => {
                        let restored = self.take(message);
                        if self.over() {
                            self.release();
                            link = self.lost(LinkedThreadFailure {
                                problem: LinkedThreadProblem::TooLarge,
                                label: None,
                                message: "This thread is too large to read here.".to_owned(),
                            });
                        } else if restored {
                            self.recover();
                            self.show();
                        }
                    }
                    Step::Item(None) => {
                        let Link::Open(stream) = &link else { continue };
                        let failure = stream.failure();
                        if failure == Some(Failure::ConnectionLost) {
                            return;
                        }
                        link = self.lost(failure_of(failure));
                    }
                },
                answer = async { Some(self.page.as_mut()?.await) }, if self.page.is_some() => {
                    self.page = None;
                    self.turned(answer.and_then(Result::ok));
                }
            }
        }
    }

    async fn open(&mut self) -> Link {
        let opened = self
            .client
            .stream(
                "peerLinks.subscribeThread",
                json!({
                    "environmentId": self.environment,
                    "threadId": self.thread,
                    "ifSnapshotMatches": self.hash,
                }),
            )
            .await;
        match opened {
            Ok(stream) => Link::Open(stream),
            Err(message) => self.lost(LinkedThreadFailure {
                problem: LinkedThreadProblem::Unreachable,
                label: None,
                message,
            }),
        }
    }

    fn lost(&mut self, failure: LinkedThreadFailure) -> Link {
        let retried = failure.problem == LinkedThreadProblem::Unreachable;
        self.failure = Some(failure);
        self.tell(&LinkedThreadFrame::Failure(self.failure.clone()));
        if retried {
            Link::Waiting(Instant::now() + self.retry)
        } else {
            Link::Ended
        }
    }

    fn meet(&mut self, frames: mpsc::Sender<LinkedThreadFrame>) {
        if self.read {
            let _ = frames.try_send(LinkedThreadFrame::View(Box::new(self.view())));
        }
        if self.failure.is_some() {
            let _ = frames.try_send(LinkedThreadFrame::Failure(self.failure.clone()));
        }
        self.viewers.push(frames);
    }

    fn tell(&mut self, frame: &LinkedThreadFrame) {
        self.viewers
            .retain(|viewer| viewer.try_send(frame.clone()).is_ok());
    }

    fn view(&mut self) -> LinkedThreadView {
        LinkedThreadView {
            title: self.title(),
            snapshot: snapshot(&mut self.state),
            earlier: self.earlier,
            oldest: self.oldest(),
        }
    }

    fn show(&mut self) {
        let view = Box::new(self.view());
        self.tell(&LinkedThreadFrame::View(view));
    }

    fn title(&self) -> String {
        self.state.projection.thread["title"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    fn take(&mut self, mut message: Value) -> bool {
        match message["kind"].as_str() {
            Some("snapshot") => {
                self.restore(&mut message);
                return true;
            }
            Some("event") => self.event(&mut message),
            _ => {}
        }
        if self.failure.take().is_some() {
            self.tell(&LinkedThreadFrame::Failure(None));
        }
        false
    }

    fn restore(&mut self, message: &mut Value) {
        restore(&mut self.state, message);
        self.changes = attended(&mut self.state);
        self.hash = text_at(message, "snapshotHash");
        self.since = self.state.sequence;
        self.latest = message["latestLocalTurnOrdinal"].as_u64();
        self.partial = message["hasMoreHistory"] == true || message["historyCursor"].is_string();
        self.cursor = next_cursor(message, "historyCursor");
        self.page = None;
        self.late.clear();
        self.pages = 0;
        self.weigh();
        self.full = false;
        self.edge = None;
        self.trim();
        self.forget();
        self.earlier = self.rest();
        self.failure = None;
        self.read = true;
    }

    fn rest(&self) -> EarlierTurns {
        if self.full {
            EarlierTurns::Full
        } else if self.cursor.is_some() {
            EarlierTurns::More
        } else {
            EarlierTurns::None
        }
    }

    fn event(&mut self, message: &mut Value) {
        self.hash = None;
        let sequence = message["sequence"].as_u64().unwrap_or_default();
        if sequence <= self.state.sequence {
            return;
        }
        let event = &message["event"];
        if self.before_the_window(event) {
            self.state.sequence = sequence;
            if self.page.is_some() {
                let id = text_at(&event["payload"], "id").unwrap_or_default();
                let event = message["event"].take();
                let size = size(&event);
                self.late.insert(
                    id,
                    Late {
                        sequence,
                        event,
                        size,
                    },
                );
                self.make_room();
            } else {
                self.since = sequence;
            }
            return;
        }
        if let Some(ordinal) = item_ordinal(event) {
            self.latest = self.latest.max(Some(ordinal));
        }
        let (kind, id) = (
            text_at(event, "type").unwrap_or_default(),
            event["payload"]["id"].clone(),
        );
        let before = self.state.projection.weight_at(&kind, &id);
        apply(&mut self.state, message);
        self.bytes = self.bytes + self.state.projection.weight_at(&kind, &id) - before;
        let moved = kind == "turn-item.updated" && self.state.projection.arrange();
        let changes: Vec<_> = std::iter::from_fn(|| self.changes.try_recv().ok()).collect();
        if self.make_room() {
            self.settle();
        } else if !moved {
            return self.pass_on(changes);
        }
        if !self.over() {
            self.show();
        }
    }

    fn pass_on(&mut self, changes: Vec<ThreadEvent>) {
        let (mut again, mut turned) = (false, false);
        for change in changes {
            match change.event {
                AgentEvent::RolledBack => again = true,
                AgentEvent::TurnStarted { .. }
                | AgentEvent::TurnCompleted { .. }
                | AgentEvent::TurnAborted { .. }
                | AgentEvent::TurnsChanged => turned = true,
                AgentEvent::ThreadChanged => {
                    let title = self.title();
                    self.tell(&LinkedThreadFrame::Title(title));
                }
                _ => self.tell(&LinkedThreadFrame::Event(change)),
            }
        }
        if again {
            self.show();
        } else if turned {
            let turns = turns(&self.state.projection);
            self.tell(&LinkedThreadFrame::Turns(turns));
        }
    }

    fn items(&self) -> impl Iterator<Item = &Value> {
        let projection = &self.state.projection;
        projection.inherited.iter().chain(&projection.turn_items)
    }

    fn weigh(&mut self) {
        let texts = [&self.cursor, &self.hash];
        self.bytes = self.state.projection.weight()
            + texts.into_iter().flatten().map(String::len).sum::<usize>();
    }

    fn over(&self) -> bool {
        self.items().count() > MOST_ITEMS || self.bytes > MOST_BYTES
    }

    fn fits(&self, items: usize, bytes: usize) -> bool {
        let late: usize = self.late.values().map(|late| late.size).sum();
        self.items().count() + self.late.len() + items <= MOST_ITEMS
            && self.bytes + late + bytes <= MOST_BYTES
    }

    fn make_room(&mut self) -> bool {
        if !self.fits(0, 0) && self.page.take().is_some() {
            self.late.clear();
            self.since = self.state.sequence;
            self.earlier = EarlierTurns::Failed;
            self.tell(&LinkedThreadFrame::Earlier(self.earlier));
        }
        self.over() && self.trim()
    }

    fn trim(&mut self) -> bool {
        if !self.over() {
            return false;
        }
        let projection = &self.state.projection;
        let open: HashSet<String> = projection
            .turn_items
            .iter()
            .filter(|item| pending(projection, item).is_some())
            .filter_map(|item| text_at(item, "id"))
            .collect();
        let room = MOST_BYTES.saturating_sub(projection.fixed_weight()) / 4 * 3;
        let edge = self
            .state
            .projection
            .keep_newest(MOST_ITEMS / 4 * 3, room, &open);
        self.edge = self.edge.max(edge);
        self.weigh();
        self.partial = true;
        self.full = true;
        self.forget();
        true
    }

    fn forget(&mut self) {
        if self.state.items.len() <= 2 * MOST_ITEMS {
            return;
        }
        let known = self.state.items.len();
        let projection = &self.state.projection;
        let held: HashSet<&str> = projection
            .inherited
            .iter()
            .chain(&projection.turn_items)
            .filter_map(|item| item["id"].as_str())
            .collect();
        self.state.items.retain(|id, _| held.contains(id.as_str()));
        self.state.forgotten += (known - self.state.items.len()) as u64;
    }

    fn release(&mut self) {
        let wanted = std::mem::take(&mut self.wanted);
        let viewers = std::mem::take(&mut self.viewers);
        let client = self.client.clone();
        let shown = self.state.forgotten + self.state.items.len() as u64;
        *self = Self {
            wanted,
            viewers,
            ..Self::new(client, &self.environment, &self.thread, self.retry)
        };
        self.state.forgotten = shown;
    }

    fn before_the_window(&self, event: &Value) -> bool {
        let Some(ordinal) = item_ordinal(event).filter(|_| self.partial) else {
            return false;
        };
        let item = &event["payload"];
        let projection = &self.state.projection;
        if projection
            .turn_items
            .iter()
            .any(|held| held["id"] == item["id"])
        {
            return false;
        }
        if self.edge.is_some_and(|edge| ordinal < edge) {
            return true;
        }
        let follows = projection.turn_items.iter().any(|held| {
            item["runId"].is_string()
                && held["runId"] == item["runId"]
                && held["ordinal"].as_u64() <= Some(ordinal)
        });
        !projection.run(&item["runId"]).is_some_and(unfinished)
            && !follows
            && self.latest.is_some_and(|latest| ordinal <= latest)
    }

    fn holds(&self, id: &str) -> bool {
        self.items().any(|item| item["id"] == id)
    }

    fn missing(&self) -> Option<&String> {
        self.wanted.iter().find(|id| !self.holds(id))
    }

    fn oldest(&self) -> Option<String> {
        self.missing().cloned().or_else(|| {
            self.items()
                .filter_map(|item| text_at(item, "id"))
                .find(|id| self.wanted.contains(id))
        })
    }

    fn reach(&mut self, through: Option<String>) {
        let Some(id) = through else { return };
        if !self.wanted.contains(&id) {
            self.wanted.push(id);
        }
        if self.read && self.page.is_none() && self.recover() {
            self.tell(&LinkedThreadFrame::Earlier(self.earlier));
        }
    }

    fn recover(&mut self) -> bool {
        if self.missing().is_none() {
            return false;
        }
        let asked = self.turn_back();
        if !asked {
            self.settle();
        }
        asked
    }

    fn turn_back(&mut self) -> bool {
        if self.full {
            return false;
        }
        let Some(cursor) = &self.cursor else {
            return false;
        };
        let asked = json!({
            "environmentId": self.environment,
            "threadId": self.thread,
            "cursor": cursor,
        });
        let client = self.client.clone();
        let answer = async move { client.call("peerLinks.threadHistoryPage", asked).await };
        self.page = Some(answer.boxed());
        self.earlier = EarlierTurns::Loading;
        true
    }

    fn turned(&mut self, page: Option<Value>) {
        let read = page.filter(|page| {
            page["snapshotSequence"].as_u64() >= Some(self.since)
                && !(page["hasMoreHistory"] == true
                    && page["nextCursor"].as_str() == self.cursor.as_deref())
        });
        let Some(mut page) = read else {
            self.late.clear();
            self.since = self.state.sequence;
            self.earlier = EarlierTurns::Failed;
            self.show();
            return;
        };
        let rows = page["items"].as_array().map_or(&[][..], Vec::as_slice);
        let unmet = page["detached"] != true
            && (page["hasEarlierUserMessage"] == true || !rows.iter().any(opens_a_turn));
        let next = next_cursor(&page, "nextCursor");
        self.full = !self.fits(rows.len(), size(&page));
        let mut late: Vec<_> = self.late.drain().map(|(_, late)| late).collect();
        if !self.full {
            late.retain(|late| Some(late.sequence) > page["snapshotSequence"].as_u64());
            late.sort_by_key(|late| late.sequence);
            self.state.projection.prepend(&mut page);
            for Late {
                sequence, event, ..
            } in late
            {
                if self.before_the_window(&event) {
                    self.since = self.since.max(sequence);
                } else {
                    self.state.projection.apply(event);
                }
            }
            self.state.projection.arrange();
            self.pages += 1;
            self.full = self.pages == MOST_PAGES && next.is_some();
            self.cursor = next;
            self.weigh();
        }
        if (self.missing().is_some() || unmet) && self.turn_back() {
            return;
        }
        self.settle();
        self.show();
    }

    fn settle(&mut self) {
        let first = self.items().find_map(|item| text_at(item, "id"));
        self.wanted = first.into_iter().collect();
        self.earlier = self.rest();
    }

    fn command(&self, item: ItemId) -> Option<(Value, Value)> {
        let projection = &self.state.projection;
        let id = self
            .state
            .items
            .iter()
            .find_map(|(id, known)| (*known == item).then_some(id))?;
        projection
            .turn_items
            .iter()
            .chain(&projection.inherited)
            .find(|record| record["type"] == "command_execution" && record["id"] == id.as_str())
            .map(|record| (record["threadId"].clone(), record["id"].clone()))
    }
}

fn attended(state: &mut State) -> mpsc::Receiver<ThreadEvent> {
    let (changes, receiver) = mpsc::channel(BACKLOG);
    state.subscribers = vec![changes];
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
    (event["type"] == "turn-item.updated")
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

fn failure_of(failure: Option<Failure>) -> LinkedThreadFailure {
    let (message, error) = match failure {
        Some(Failure::Refused(message, error)) => (message, error),
        _ => {
            return LinkedThreadFailure {
                problem: LinkedThreadProblem::Unreachable,
                label: None,
                message: String::new(),
            };
        }
    };
    let problem = (error["_tag"] == "PeerLinkThreadReadError")
        .then(|| serde_json::from_value(error["reason"].clone()).ok())
        .flatten()
        .unwrap_or(LinkedThreadProblem::Unknown);
    LinkedThreadFailure {
        problem,
        label: text_at(&error, "label"),
        message,
    }
}
