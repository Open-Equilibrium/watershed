use std::sync::{Arc, Mutex};

use futures_util::FutureExt;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::fake_t3::{Fake, chunk, ok};
use super::linked_model::Chance;
use super::thread::{RECORDS, SUBSCRIBE, attach, event, projection, run};
use super::until;
use crate::backlog;
use crate::event::AgentEvent;
use crate::service::sets::{set_missing, tell_missing};
use crate::thread::{Snapshot, Thread, ThreadEvent};
use crate::{ChatItem, ItemId};

const WINDOW: usize = 6;
const PAGE: usize = 4;
const TURN: u64 = 1_000;
const SETUP: &str = "subscribeWorktreeSetup";

#[derive(Default)]
struct There {
    sequence: u64,
    runs: Vec<Value>,
    items: Vec<Value>,
    messages: Vec<Value>,
    requests: Vec<Value>,
    checkpoints: Vec<Value>,
    wholes: usize,
    size: usize,
    stream: String,
    unread: Option<Gate>,
    unsent: Option<tokio::sync::mpsc::UnboundedSender<Message>>,
    setup: Option<Value>,
}

struct Gate {
    read: tokio::sync::mpsc::UnboundedSender<()>,
    go: std::sync::mpsc::Receiver<()>,
}

fn at(seconds: usize) -> String {
    format!(
        "2026-11-15T10:{:02}:{:02}.000Z",
        seconds / 60 % 60,
        seconds % 60
    )
}

fn is_hidden(run: &Value) -> bool {
    run["status"] == "rolled_back"
}

impl There {
    fn new() -> Self {
        let mut there = Self {
            size: WINDOW,
            ..Self::default()
        };
        there.items.extend((1..=5).map(|n| {
            json!({"id": format!("source-{n}"), "threadId": "source", "type": "command_execution",
                "status": "completed", "ordinal": n, "runId": "source-run", "output": "from the source"})
        }));
        there
    }

    fn own(&self) -> impl DoubleEndedIterator<Item = &Value> {
        self.items
            .iter()
            .filter(|item| item["threadId"] != "source")
    }

    fn visible(&self) -> Vec<Value> {
        let hidden = |item: &&Value| {
            let mut runs = self.runs.iter();
            runs.any(|run| run["id"] == item["runId"] && is_hidden(run))
        };
        let rows = self.items.iter().filter(|item| !hidden(item)).map(|item| {
            let local = item["threadId"] != "source";
            json!({"visibility": if local { "local" } else { "inherited" }, "item": item})
        });
        rows.collect()
    }

    fn records(&self) -> Value {
        projection(json!({"runs": self.runs, "runtimeRequests": self.requests,
            "checkpoints": self.checkpoints}))
    }

    fn whole(&self) -> Value {
        let mut projection = self.records();
        projection["messages"] = json!(self.messages);
        projection["turnItems"] = json!(self.own().collect::<Vec<_>>());
        projection["visibleTurnItems"] = json!(self.visible());
        json!({"kind": "snapshot", "snapshotSequence": self.sequence, "projection": projection})
    }

    fn page(&self, end: usize, size: usize) -> (Vec<Value>, Value) {
        let rows = self.visible();
        let from = end.min(rows.len()).saturating_sub(size);
        let cursor = (from > 0).then(|| rows[from]["item"]["ordinal"].to_string());
        (rows[from..end].to_vec(), json!(cursor))
    }

    fn window(&self) -> Value {
        let (rows, cursor) = self.page(self.visible().len(), self.size);
        let asked = |item: &Value| {
            let mut requests = self.requests.iter();
            requests.any(|asked| asked["id"] == item["requestId"] && asked["status"] == "pending")
        };
        let shown = |item: &Value| rows.iter().any(|row| row["item"]["id"] == item["id"]);
        let own: Vec<_> = self.own().filter(|item| shown(item)).collect();
        let retained = self.own().filter(|item| !shown(item) && asked(item));
        let items: Vec<_> = own.iter().copied().chain(retained).collect();
        let runs = self.runs.iter().filter(|run| {
            own.iter().any(|item| item["runId"] == run["id"]) || Some(*run) == self.runs.last()
        });
        let runs: Vec<_> = runs.collect();
        let of_run = |record: &&Value| runs.iter().any(|run| run["id"] == record["runId"]);
        let mut projection = self.records();
        projection["runs"] = json!(runs);
        projection["runtimeRequests"] = json!(self.requests);
        projection["checkpoints"] =
            json!(self.checkpoints.iter().filter(of_run).collect::<Vec<_>>());
        projection["messages"] = json!(self.messages.iter().filter(of_run).collect::<Vec<_>>());
        projection["turnItems"] = json!(items);
        projection["visibleTurnItems"] = json!(rows);
        let running = self.own().filter(|item| item["status"] == "running");
        let nodes = running.filter_map(|item| {
            let id = item["id"].as_str()?.strip_prefix("turn-item:")?;
            Some(json!({"id": format!("node:{id}"), "status": "running"}))
        });
        projection["nodes"] = nodes.collect();
        json!({"kind": "snapshot", "snapshotSequence": self.sequence, "projection": projection,
            "hasMoreHistory": cursor.is_string(), "historyCursor": cursor,
            "latestLocalTurnOrdinal": self.own().last().map(|item| item["ordinal"].clone())})
    }

    fn history(&self, asked: &str) -> Value {
        let asked = asked.split_once("/history?cursor=").unwrap().1;
        let (cursor, view) = asked.split_once('&').unwrap_or((asked, ""));
        let after: u64 = cursor.parse().unwrap();
        let rows = self.visible();
        let end = rows.partition_point(|row| row["item"]["ordinal"].as_u64() < Some(after));
        let (mut rows, cursor) = self.page(end, PAGE);
        if !view.is_empty() {
            rows.retain(|row| row["item"]["type"] != "command_execution");
        }
        json!({"snapshotSequence": self.sequence, "items": rows, "nextCursor": cursor,
            "hasMoreHistory": cursor.is_string()})
    }

    fn told(&mut self, kind: &str, record: &Value) -> Value {
        self.sequence += 1;
        event(self.sequence, kind, record.clone())
    }

    fn begin(&mut self) -> Vec<Value> {
        let number = self.runs.len() + 1;
        let mut events = Vec::new();
        if number > 1 {
            events.extend(self.finish(number - 2, "completed"));
        }
        let message = json!({"id": format!("m{number}"), "role": "user", "runId": format!("r{number}"),
            "text": format!("ask {number}"), "createdAt": at(number)});
        let run = run(
            &format!("r{number}"),
            number as u64,
            "running",
            &format!("m{number}"),
        );
        self.messages.push(message.clone());
        self.runs.push(run.clone());
        events.push(self.told("message.updated", &message));
        events.push(self.told("run.created", &run));
        let mut asked = self.fresh(number - 1, "user_message", "completed");
        asked["messageId"] = message["id"].clone();
        asked["text"] = message["text"].clone();
        events.push(self.put(asked));
        events
    }

    fn finish(&mut self, run: usize, status: &str) -> Option<Value> {
        if is_hidden(&self.runs[run]) {
            return None;
        }
        self.runs[run]["status"] = json!(status);
        self.runs[run]["completedAt"] = json!(at(run));
        let run = self.runs[run].clone();
        Some(self.told("run.updated", &run))
    }

    fn fresh(&self, run: usize, kind: &str, status: &str) -> Value {
        let id = &self.runs[run]["id"];
        let of_run = self.own().filter(|item| item["runId"] == *id);
        let last = of_run.filter_map(|item| item["ordinal"].as_u64()).max();
        let ordinal = last.unwrap_or((run as u64 + 1) * TURN) + 1;
        json!({"id": format!("turn-item:provider:i{ordinal}"), "input": format!("make {ordinal}"), "threadId": "thread-1", "runId": id, "type": kind,
            "ordinal": ordinal, "status": status, "startedAt": at(ordinal as usize % 60)})
    }

    fn put(&mut self, item: Value) -> Value {
        match self
            .items
            .iter_mut()
            .find(|known| known["id"] == item["id"])
        {
            Some(known) => *known = item.clone(),
            None => {
                let after = |other: &Value| {
                    other["threadId"] != "source"
                        && other["ordinal"].as_u64() > item["ordinal"].as_u64()
                };
                let place = self.items.iter().position(after);
                self.items
                    .insert(place.unwrap_or(self.items.len()), item.clone());
            }
        }
        self.told("turn-item.updated", &item)
    }

    fn command(&mut self, run: usize, status: &str) -> Value {
        let item = self.fresh(run, "command_execution", status);
        self.put(item)
    }

    fn end(&mut self, id: &Value, exit: i64) -> Value {
        let mut item = self
            .items
            .iter()
            .find(|item| item["id"] == *id)
            .unwrap()
            .clone();
        item["status"] = json!("completed");
        item["completedAt"] = json!(at(59));
        item["exitCode"] = json!(exit);
        item["output"] = json!(format!("ended with {exit}"));
        self.put(item)
    }

    fn ask(&mut self, run: usize) -> Vec<Value> {
        let mut item = self.fresh(run, "approval_request", "running");
        let request =
            json!({"id": format!("q-{}", item["id"].as_str().unwrap()), "status": "pending"});
        item["requestId"] = request["id"].clone();
        item["requestKind"] = json!("command");
        self.requests.push(request.clone());
        vec![
            self.told("runtime-request.updated", &request),
            self.put(item),
        ]
    }

    fn undo(&mut self) -> Option<Value> {
        let run = self.runs.iter().rposition(|run| !is_hidden(run))?;
        self.finish(run, "rolled_back")
    }
}

struct Host {
    there: Arc<Mutex<There>>,
    fake: Fake,
    thread: Thread,
}

impl Host {
    async fn open(there: There) -> Self {
        let host = Self::attach(there).await;
        host.settled().await;
        host
    }

    async fn attach(there: There) -> Self {
        let there = Arc::new(Mutex::new(there));
        let (asked, paged) = (there.clone(), there.clone());
        let fake = Fake::start_with_pages(
            move |tag, payload, id| {
                let mut there = asked.lock().unwrap();
                match tag {
                    SUBSCRIBE if payload["acceptBoundedSnapshot"] == true => {
                        id.clone_into(&mut there.stream);
                        vec![chunk(id, vec![there.window()])]
                    }
                    SUBSCRIBE => {
                        there.wholes += 1;
                        let whole = chunk(id, vec![there.whole()]);
                        match there.unsent.take() {
                            Some(unsent) => {
                                unsent.send(whole).unwrap();
                                Vec::new()
                            }
                            None => vec![whole],
                        }
                    }
                    RECORDS => vec![ok(id, there.records())],
                    "orchestration.getTurnItem" => {
                        let mut items = there.own();
                        let item = items.find(|item| item["id"] == payload["itemId"]);
                        vec![ok(id, json!({"item": item}))]
                    }
                    SETUP if there.setup.is_some() => vec![chunk(id, vec![json!(there.setup)])],
                    _ => vec![ok(id, json!({}))],
                }
            },
            move |path| {
                let mut there = paged.lock().unwrap();
                let page = there.history(path);
                let gate = there.unread.take();
                drop(there);
                if let Some(gate) = gate {
                    gate.read.send(()).unwrap();
                    gate.go.recv().unwrap();
                }
                page
            },
        )
        .await;
        let thread = attach(&fake).await;
        Self {
            there,
            fake,
            thread,
        }
    }

    async fn settled(&self) {
        let (sequence, prompts) = {
            let there = self.there.lock().unwrap();
            let shown = there.runs.iter().filter(|run| !is_hidden(run));
            (there.sequence, shown.count())
        };
        until(format!("event {sequence} and every prompt"), || {
            let now = self.thread.snapshot();
            let known = now.turns.iter().filter(|turn| !turn.prompt.is_empty());
            now.sequence == sequence && known.count() == prompts
        })
        .await;
    }

    async fn tell(&self, change: impl FnOnce(&mut There) -> Vec<Value>) {
        {
            let mut there = self.there.lock().unwrap();
            for told in change(&mut there) {
                self.fake.answer(chunk(&there.stream, vec![told]));
            }
        }
        self.settled().await;
    }

    async fn complete(&self) -> Snapshot {
        let mut snapshot = self.thread.snapshot();
        self.thread.complete(&mut snapshot, Some(0)).await.unwrap();
        snapshot
    }

    async fn unwindowed(&self) -> Self {
        let there = {
            let there = self.there.lock().unwrap();
            There {
                sequence: there.sequence,
                runs: there.runs.clone(),
                items: there.items.clone(),
                messages: there.messages.clone(),
                requests: there.requests.clone(),
                checkpoints: there.checkpoints.clone(),
                size: usize::MAX,
                ..There::default()
            }
        };
        Self::open(there).await
    }
}

fn plain(items: &[ChatItem]) -> Vec<Value> {
    let bare = |item: &ChatItem| {
        json!(ChatItem {
            id: ItemId(0),
            ..item.clone()
        })
    };
    items.iter().map(bare).collect()
}

struct Shown {
    items: Vec<ChatItem>,
    events: backlog::Receiver<ThreadEvent>,
    whole: bool,
}

impl Shown {
    async fn of(host: &Host, whole: bool) -> Self {
        let (mut snapshot, events) = host.thread.subscribe();
        if whole {
            host.thread.complete(&mut snapshot, Some(0)).await.unwrap();
        }
        while let Some(cursor) = &snapshot.earlier
            && snapshot.transcript.is_empty()
        {
            let page = host.thread.earlier(cursor).await.unwrap();
            (snapshot.transcript, snapshot.earlier) = (page.items, page.cursor);
        }
        Self {
            items: snapshot.transcript,
            events,
            whole,
        }
    }

    async fn catch_up(&mut self, host: &Host) {
        while let Some(told) = self.events.recv().now_or_never() {
            match told.map(|told| told.event) {
                None | Some(AgentEvent::RolledBack) => *self = Self::of(host, self.whole).await,
                Some(event) => self.take_in(event),
            }
        }
    }

    fn take_in(&mut self, event: AgentEvent) {
        let items = &mut self.items;
        fn find(items: &mut [ChatItem], id: ItemId) -> Option<&mut ChatItem> {
            items.iter_mut().find(|item| item.id == id)
        }
        match event {
            AgentEvent::ItemStarted {
                turn,
                item,
                kind,
                detail,
                at_ms,
                attached,
            } => {
                assert!(find(items, item).is_none(), "{item:?} started twice");
                if !self.whole && items[0].turn.0 > turn.0 {
                    return;
                }
                items.push(ChatItem {
                    id: item,
                    turn,
                    kind,
                    detail,
                    text: String::new(),
                    status: None,
                    duration_ms: None,
                    at_ms,
                    attached,
                });
            }
            AgentEvent::ItemUpdated {
                item,
                detail,
                attached,
            } => {
                if let Some(item) = find(items, item) {
                    (item.detail, item.attached) = (detail, attached);
                }
            }
            AgentEvent::ContentDelta { item, delta } => {
                if let Some(item) = find(items, item) {
                    item.text += &delta;
                }
            }
            AgentEvent::ItemCompleted {
                item,
                text,
                status,
                duration_ms,
                at_ms,
                attached,
                ..
            } => {
                if let Some(item) = find(items, item) {
                    (item.text, item.status) = (text, Some(status));
                    (item.duration_ms, item.at_ms) = (duration_ms, at_ms);
                    item.attached = attached;
                }
            }
            _ => {}
        }
    }

    fn assert_true(&self, whole: &[ChatItem], when: &str) {
        for item in &self.items {
            let now = whole.iter().find(|now| now.id == item.id);
            assert_eq!(now, Some(item), "{when}");
        }
        let first = self.items.first().map(|first| first.id);
        let from = whole.iter().position(|item| Some(item.id) == first);
        for item in &whole[from.unwrap_or(whole.len())..] {
            assert!(self.items.contains(item), "{when}: {item:?} is not shown");
        }
        if self.whole {
            assert_eq!(self.items.len(), whole.len(), "{when}");
        }
    }
}

fn in_order(mut snapshot: Snapshot) -> Snapshot {
    let requests = &mut snapshot.requests;
    requests.sort_by(|one, other| one.id.0.cmp(&other.id.0));
    let tasks = &mut snapshot.activity.background;
    tasks.sort_by(|one, other| one.id.cmp(&other.id));
    snapshot.transcript.sort_by_key(|item| item.turn.0);
    snapshot
}

async fn assert_same(host: &Host, when: &str) -> Vec<ChatItem> {
    let there = host.unwindowed().await;
    let mut then = in_order(there.thread.snapshot());
    until(format!("what is open: {when}"), || {
        let now = in_order(host.thread.snapshot());
        now.requests == then.requests && now.activity.background == then.activity.background
    })
    .await;
    let now = in_order(host.complete().await);
    assert_eq!((now.earlier.as_ref(), then.earlier.as_ref()), (None, None));
    let (shown, true_items) = (plain(&now.transcript), plain(&then.transcript));
    for (shown, item) in shown.iter().zip(&true_items) {
        assert_eq!(shown, item, "{when}");
    }
    assert_eq!(shown.len(), true_items.len(), "{when}");
    then.activity.revision = now.activity.revision;
    assert_eq!(now.activity, then.activity, "{when}");
    assert_eq!(now.turns, then.turns, "{when}");
    let (statistics, record) = (host.thread.statistics(), host.thread.record());
    assert_eq!(statistics.await, there.thread.statistics().await, "{when}");
    assert_eq!(record.await, there.thread.record().await, "{when}");
    now.transcript
}

#[tokio::test(flavor = "multi_thread")]
async fn a_window_with_its_pages_is_the_whole_thread_whatever_happens() {
    for seed in 0..12 {
        let mut chance = Chance(seed);
        let mut there = There::new();
        for _ in 0..1 + chance.below(6) {
            there.begin();
            let run = there.runs.len() - 1;
            for _ in 0..chance.below(5) {
                there.command(run, ["running", "completed"][chance.below(2)]);
            }
        }
        let host = Host::open(there).await;
        let mut shown = [Shown::of(&host, true).await, Shown::of(&host, false).await];
        for step in 0..16 {
            let when = format!("seed {seed}, step {step}");
            let act = chance.below(9);
            let some = chance.below(1_000);
            host.tell(|there| {
                let newest = there.runs.len() - 1;
                let running: Vec<Value> = there
                    .own()
                    .filter(|item| item["status"] == "running")
                    .map(|item| item["id"].clone())
                    .collect();
                match act {
                    0 => there.begin(),
                    1 => there.undo().into_iter().collect(),
                    2 => vec![there.command(some % (newest + 1), "running")],
                    3 => vec![there.command(some % (newest + 1), "completed")],
                    4 => there.ask(some % (newest + 1)),
                    5 | 6 if !running.is_empty() => {
                        let id = &running[some % running.len()];
                        let mut events = Vec::new();
                        let name = format!("q-{}", id.as_str().unwrap());
                        if let Some(asked) = there.requests.iter_mut().find(|r| r["id"] == *name) {
                            asked["status"] = json!("resolved");
                            let asked = asked.clone();
                            events.push(there.told("runtime-request.updated", &asked));
                        }
                        events.push(there.end(id, some as i64 % 2));
                        events
                    }
                    _ => vec![there.command(newest, "completed")],
                }
            })
            .await;
            if act == 7 {
                host.fake.drop_connection();
                for shown in &mut shown {
                    while shown.events.recv().await.is_some() {}
                }
                host.settled().await;
            }
            for shown in &mut shown {
                shown.catch_up(&host).await;
            }
            let whole = assert_same(&host, &when).await;
            for shown in &shown {
                shown.assert_true(&whole, &when);
            }
        }
    }
}

fn long(turns: usize, commands: usize) -> There {
    let mut there = There::new();
    for run in 0..turns {
        there.begin();
        for _ in 0..commands {
            there.command(run, "completed");
        }
    }
    there
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_holds_what_happened_while_it_was_read() {
    let host = Host::open(long(4, 3)).await;
    let cursor = host.thread.snapshot().earlier.unwrap();
    let (read, mut was_read) = tokio::sync::mpsc::unbounded_channel();
    let (go, may_go) = std::sync::mpsc::channel();
    host.there.lock().unwrap().unread = Some(Gate { read, go: may_go });
    let news = async {
        was_read.recv().await.unwrap();
        host.tell(|there| {
            let known = json!("turn-item:provider:i2003");
            vec![there.end(&known, 1), there.command(1, "completed")]
        })
        .await;
        go.send(()).unwrap();
    };
    let (page, ()) = tokio::join!(host.thread.earlier(&cursor), news);
    let page = page.unwrap();
    let ended: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.turn.0 == 2)
        .map(|item| (&*item.text, item.status))
        .collect();
    let completed = Some(crate::ItemStatus::Completed);
    let failed = Some(crate::ItemStatus::Failed);
    assert_eq!(
        ended,
        [("ended with 1", failed), ("", completed), ("", completed)],
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_read_from_the_turn_a_client_names() {
    let host = Host::open(long(8, 3)).await;
    let whole = plain(&host.complete().await.transcript);
    let window = plain(&host.thread.snapshot().transcript);
    let mut lengths = Vec::new();
    for turn in (0..=8).rev() {
        let mut read = host.thread.snapshot();
        host.thread.complete(&mut read, Some(turn)).await.unwrap();
        let shown = plain(&read.transcript);
        assert!(whole.ends_with(&shown), "from turn {turn}");
        let left = &whole[..whole.len() - shown.len()];
        let starts_later = |item: &Value| item["turn"].as_u64() < Some(turn);
        assert!(left.iter().all(starts_later), "from turn {turn}");
        assert_eq!(read.earlier.is_none(), left.is_empty(), "from turn {turn}");
        lengths.push(shown.len());
    }
    assert!(lengths[0] < whole.len() && lengths[0] >= window.len());
    assert!(lengths.is_sorted());
    assert_eq!(lengths[8], whole.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_above_the_window_can_still_be_used() {
    let mut there = long(4, 3);
    there.checkpoints = vec![json!({"id": "after-1", "scopeId": "root", "runId": "r1",
        "status": "ready", "appRunOrdinal": 1})];
    there.runs[0]["status"] = json!("failed");
    there.runs[0]["workspacePreparation"] = json!({"type": "worktree"});
    let mut failed = there.fresh(0, "error", "failed");
    failed["failure"] = json!({"code": "workspace_preparation_failed", "message": "git failed"});
    there.put(failed);
    let host = Host::open(there).await;
    let output = "orchestration.subscribeCommandOutput";
    let (whole, thread) = (host.complete().await, &host.thread);
    assert!(whole.turns[0].retryable);
    thread.retry_setup(1).await.unwrap();
    let old = whole.transcript.iter().find(|item| item.turn.0 == 1);
    let old = old.unwrap().id.0 + 1;
    let _output = thread.command_output(ItemId(old)).await.unwrap();
    host.fake.received(output, 1).await;
    assert_eq!(
        host.fake.payloads(output),
        [json!({"threadId": "thread-1", "itemId": "turn-item:provider:i1002"})]
    );
    assert_eq!(thread.revert(2, false).await.unwrap(), "ask 2");
    let asked = host.fake.payloads("orchestration.dispatchCommand");
    assert_eq!(asked.last().unwrap()["checkpointId"], "after-1");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newest_turn_longer_than_the_window_keeps_its_prompt() {
    let mut there = long(1, 1);
    there.begin();
    for _ in 0..4 * WINDOW {
        there.command(1, "completed");
    }
    let setup = |phase: &str, ended: Value| {
        json!({"threadId": "thread-1", "phase": phase, "startedAt": at(0), "endedAt": ended,
            "stages": [], "sequence": 1, "attemptId": "one"})
    };
    there.setup = Some(setup("running", Value::Null));
    let host = Host::open(there).await;
    let is_set_up = || host.thread.snapshot().activity.setup.is_some();
    until("the setup".to_owned(), is_set_up).await;
    host.fake.push(SETUP, vec![setup("failed", json!(at(0)))]);
    until("no setup from before the turn".to_owned(), || !is_set_up()).await;
    host.there.lock().unwrap().setup = None;
    let now = host.thread.snapshot();
    assert_eq!(now.transcript.len(), WINDOW);
    let prompts: Vec<_> = now.turns.iter().map(|turn| &*turn.prompt).collect();
    assert_eq!(prompts, ["ask 1", "ask 2"]);
    assert_same(&host, "opened").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn statistics_read_a_long_thread_only_once() {
    let host = Host::open(long(4, 3)).await;
    let wholes = || host.there.lock().unwrap().wholes;
    let calls = async || host.thread.statistics().await.unwrap().tools[0].succeeded;
    assert_eq!((wholes(), calls().await), (0, 12));
    host.tell(|there| vec![there.command(3, "completed")]).await;
    assert_eq!((wholes(), calls().await), (1, 13));
    assert_eq!((wholes(), calls().await), (1, 13));
    host.tell(|there| vec![there.command(0, "completed")]).await;
    assert_eq!((calls().await, wholes()), (14, 2));
}

#[tokio::test(flavor = "multi_thread")]
async fn statistics_count_again_what_changed_while_the_thread_was_read() {
    let host = Host::open(long(4, 3)).await;
    let calls = async || host.thread.statistics().await.unwrap().tools[0].succeeded;
    let (unsent, mut whole) = tokio::sync::mpsc::unbounded_channel();
    host.there.lock().unwrap().unsent = Some(unsent);
    let change = async {
        let whole = whole.recv().await.unwrap();
        host.tell(|there| vec![there.command(0, "completed")]).await;
        host.fake.answer(whole);
    };
    let ((), first) = tokio::join!(change, calls());
    assert!([12, 13].contains(&first));
    assert_eq!(calls().await, 13);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_told_above_the_window_is_not_sent_again() {
    let mut there = long(4, 1);
    let mut steer = there.fresh(0, "user_message", "completed");
    steer["messageId"] = json!("steer");
    steer["text"] = json!("go on");
    there.put(steer);
    let (read, mut was_read) = tokio::sync::mpsc::unbounded_channel();
    let (go, may_go) = std::sync::mpsc::channel();
    there.unread = Some(Gate { read, go: may_go });
    let host = Host::attach(there).await;
    was_read.recv().await.unwrap();
    let sent = || {
        let dispatched = host.fake.payloads("orchestration.dispatchCommand");
        let ids = dispatched.iter().map(|sent| sent["messageId"].clone());
        ids.collect::<Vec<_>>()
    };
    host.thread.send_once("steer", "go on", true).await.unwrap();
    assert_eq!(sent(), Vec::<Value>::new());
    host.thread.send_once("new", "go on", true).await.unwrap();
    assert_eq!(sent(), ["new"]);
    go.send(()).unwrap();
}

#[test]
fn a_missing_set_is_told_after_the_turn_that_lost_it_once_that_is_read() {
    let told = |turns: &[u64], reaches_start| {
        let item = |turn: &u64| ChatItem {
            id: ItemId(*turn),
            ..set_missing(*turn)
        };
        let mut items: Vec<_> = turns.iter().map(item).collect();
        tell_missing(&mut items, reaches_start, 4);
        let notice = set_missing(4).id;
        items.iter().position(|item| item.id == notice)
    };
    assert_eq!(told(&[3, 4, 5], false), Some(2));
    assert_eq!(told(&[5, 6], false), None);
    assert_eq!(told(&[5, 6], true), Some(0));
    assert_eq!(told(&[], false), None);
}
