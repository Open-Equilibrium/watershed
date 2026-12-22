use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use super::record::{ended, turns};
use super::stream::{apply, restore, snapshot};
use super::{BACKLOG, CommandOutputFrame, CommandOutputKind, Snapshot, State, Thread, ThreadEvent};
use super::{Projection, Turn};
use crate::event::{AgentEvent, ItemId};
use crate::t3::{Client, Failure, Subscription, size};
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

struct Page {
    answer: BoxFuture<'static, Result<Value, String>>,
    since: u64,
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
    pages: usize,
    bytes: usize,
    full: bool,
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
            pages: 0,
            bytes: 0,
            full: false,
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
                        if self.take(message) {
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
                answer = async { Some(self.page.as_mut()?.answer.as_mut().await) }, if self.page.is_some() => {
                    let (Some(answer), Some(asked)) = (answer, self.page.take()) else { continue };
                    self.turned(answer, asked.since);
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
        self.pages = 0;
        self.bytes = self.state.projection.weight();
        self.full = false;
        self.trim();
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
        if self.before_the_window(&message["event"]) {
            let sequence = message["sequence"].as_u64().unwrap_or_default();
            self.state.sequence = self.state.sequence.max(sequence);
            self.since = self.since.max(sequence);
            return;
        }
        if let Some(ordinal) = item_ordinal(&message["event"]) {
            self.latest = self.latest.max(Some(ordinal));
        }
        let kind = message["event"]["type"].as_str().unwrap_or_default();
        let (kind, id) = (kind.to_owned(), message["event"]["payload"]["id"].clone());
        let before = self.state.projection.weight_of(&kind, &id);
        apply(&mut self.state, message);
        self.bytes = self.bytes + self.state.projection.weight_of(&kind, &id) - before;
        let (mut again, mut turned) = (false, false);
        while let Ok(change) = self.changes.try_recv() {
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
        if self.trim() {
            self.settle();
            self.tell(&LinkedThreadFrame::Earlier(self.earlier));
        }
    }

    fn items(&self) -> impl Iterator<Item = &Value> {
        let projection = &self.state.projection;
        projection.inherited.iter().chain(&projection.turn_items)
    }

    fn trim(&mut self) -> bool {
        if self.items().count() <= MOST_ITEMS && self.bytes <= MOST_BYTES {
            return false;
        }
        self.state
            .projection
            .keep_newest(MOST_ITEMS / 4 * 3, MOST_BYTES / 4 * 3);
        self.bytes = self.state.projection.weight();
        self.page = None;
        self.partial = true;
        self.full = true;
        true
    }

    fn before_the_window(&self, event: &Value) -> bool {
        let Some(ordinal) = item_ordinal(event).filter(|_| self.partial) else {
            return false;
        };
        let item = &event["payload"];
        let projection = &self.state.projection;
        let unfinished = projection.run(&item["runId"]).is_some_and(|run| {
            matches!(
                run["status"].as_str(),
                Some("preparing" | "queued" | "starting" | "running" | "waiting")
            )
        });
        let follows = projection.turn_items.iter().any(|held| {
            held["id"] == item["id"]
                || item["runId"].is_string()
                    && held["runId"] == item["runId"]
                    && held["ordinal"].as_u64() <= Some(ordinal)
        });
        !unfinished && !follows && self.latest.is_some_and(|latest| ordinal <= latest)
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
        self.page = Some(Page {
            answer: async move { client.call("peerLinks.threadHistoryPage", asked).await }.boxed(),
            since: self.since,
        });
        self.earlier = EarlierTurns::Loading;
        true
    }

    fn turned(&mut self, answer: Result<Value, String>, since: u64) {
        let page = answer.ok().filter(|page| {
            !(page["hasMoreHistory"] == true
                && page["nextCursor"].as_str() == self.cursor.as_deref())
        });
        let sequence = page
            .as_ref()
            .and_then(|page| page["snapshotSequence"].as_u64());
        let Some(mut page) = page.filter(|_| sequence >= Some(self.since)) else {
            if sequence < Some(since) || !self.turn_back() {
                self.earlier = EarlierTurns::Failed;
                self.show();
            }
            return;
        };
        let rows = page["items"].as_array().map_or(&[][..], Vec::as_slice);
        let unmet = page["detached"] != true
            && (page["hasEarlierUserMessage"] == true || !rows.iter().any(opens_a_turn));
        let next = next_cursor(&page, "nextCursor");
        self.full =
            self.items().count() + rows.len() > MOST_ITEMS || self.bytes + size(&page) > MOST_BYTES;
        if !self.full {
            self.state.projection.prepend(&mut page);
            self.bytes = self.state.projection.weight();
            self.pages += 1;
            self.full = self.pages == MOST_PAGES && next.is_some();
            self.cursor = next;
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
