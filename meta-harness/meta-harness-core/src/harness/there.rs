use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use futures_util::FutureExt;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

use super::fake_t3::{Fake, chunk, ok};
use super::{RECORDS, SUBSCRIBE, event, projection, run};

pub const WINDOW: usize = 6;
pub const PAGE: usize = 4;
pub const TURN: u64 = 1_000;
pub const SETUP: &str = "subscribeWorktreeSetup";

#[derive(Default)]
pub struct There {
    pub sequence: u64,
    pub runs: Vec<Value>,
    pub items: Vec<Value>,
    pub messages: Vec<Value>,
    pub requests: Vec<Value>,
    pub checkpoints: Vec<Value>,
    pub wholes: usize,
    pub windows: usize,
    pub deltas: bool,
    pub size: usize,
    pub stream: String,
    pub asked: Option<mpsc::UnboundedSender<Asked>>,
    pub unsent: VecDeque<Message>,
    pub held_whole: Option<mpsc::UnboundedSender<Message>>,
    pub setup: Option<Value>,
}

pub struct Asked {
    pub path: String,
    pub page: Option<Value>,
    pub answer: oneshot::Sender<Value>,
}

impl Asked {
    pub fn is_of_the_recall(&self) -> bool {
        self.path.contains("&view=")
    }
}

pub fn at(seconds: usize) -> String {
    format!(
        "2026-11-15T10:{:02}:{:02}.000Z",
        seconds / 60 % 60,
        seconds % 60
    )
}

fn message_of(item: &Value) -> String {
    format!("message-{}", item["id"].as_str().unwrap())
}

pub fn is_hidden(run: &Value) -> bool {
    run["status"] == "rolled_back"
}

impl There {
    pub fn new() -> Self {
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

    pub fn own(&self) -> impl DoubleEndedIterator<Item = &Value> {
        self.items
            .iter()
            .filter(|item| item["threadId"] != "source")
    }

    pub fn visible(&self) -> Vec<Value> {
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

    pub fn records(&self) -> Value {
        projection(json!({"runs": self.runs, "runtimeRequests": self.requests,
            "checkpoints": self.checkpoints}))
    }

    pub fn whole(&self) -> Value {
        let mut projection = self.records();
        projection["messages"] = json!(self.messages);
        projection["turnItems"] = json!(self.own().collect::<Vec<_>>());
        projection["visibleTurnItems"] = json!(self.visible());
        json!({"kind": "snapshot", "snapshotSequence": self.sequence, "projection": projection})
    }

    pub fn page(&self, end: usize, size: usize) -> (Vec<Value>, Value) {
        let rows = self.visible();
        let from = end.min(rows.len()).saturating_sub(size);
        let cursor = (from > 0).then(|| rows[from]["item"]["ordinal"].to_string());
        (rows[from..end].to_vec(), json!(cursor))
    }

    pub fn window(&self) -> Value {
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

    pub fn history(&self, asked: &str) -> Value {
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

    pub fn told(&mut self, kind: &str, record: &Value) -> Value {
        self.sequence += 1;
        event(self.sequence, kind, record.clone())
    }

    pub fn begin(&mut self) -> Vec<Value> {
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

    pub fn finish(&mut self, run: usize, status: &str) -> Option<Value> {
        if is_hidden(&self.runs[run]) {
            return None;
        }
        self.runs[run]["status"] = json!(status);
        self.runs[run]["completedAt"] = json!(at(run));
        let run = self.runs[run].clone();
        Some(self.told("run.updated", &run))
    }

    pub fn fresh(&self, run: usize, kind: &str, status: &str) -> Value {
        let id = &self.runs[run]["id"];
        let of_run = self.own().filter(|item| item["runId"] == *id);
        let last = of_run.filter_map(|item| item["ordinal"].as_u64()).max();
        let ordinal = last.unwrap_or((run as u64 + 1) * TURN) + 1;
        let turn = run + 1;
        assert!(
            ordinal / TURN == turn as u64,
            "turn {turn} of the stage holds no more than {TURN} items"
        );
        json!({"id": format!("turn-item:provider:i{ordinal}"), "input": format!("make {ordinal}"), "threadId": "thread-1", "runId": id, "type": kind,
            "ordinal": ordinal, "status": status, "startedAt": at(ordinal as usize % 60)})
    }

    pub fn put(&mut self, item: Value) -> Value {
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

    pub fn command(&mut self, run: usize, status: &str) -> Value {
        let item = self.fresh(run, "command_execution", status);
        self.put(item)
    }

    pub fn end(&mut self, id: &Value, exit: i64) -> Value {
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

    pub fn settle(&mut self, id: &Value, exit: i64) -> Vec<Value> {
        let name = format!("q-{}", id.as_str().unwrap());
        let asked = self.requests.iter_mut().find(|asked| asked["id"] == *name);
        let resolved = asked.map(|asked| {
            asked["status"] = json!("resolved");
            asked.clone()
        });
        let mut events = Vec::new();
        if let Some(resolved) = resolved {
            events.push(self.told("runtime-request.updated", &resolved));
        }
        events.push(self.end(id, exit));
        events
    }

    pub fn ask(&mut self, run: usize) -> Vec<Value> {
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

    pub fn answer(&mut self, run: usize) -> Vec<Value> {
        let mut item = self.fresh(run, "assistant_message", "running");
        item["text"] = json!("");
        let message = json!({"id": message_of(&item), "role": "assistant", "runId": item["runId"],
            "text": "", "streaming": true, "createdAt": at(0)});
        self.messages.push(message.clone());
        item["messageId"] = message["id"].clone();
        vec![self.told("message.updated", &message), self.put(item)]
    }

    pub fn writing(&mut self) -> Option<&mut Value> {
        let mut items = self.items.iter_mut().rev();
        items.find(|item| item["type"] == "assistant_message" && item["status"] == "running")
    }

    pub fn write(&mut self, more: &str) -> Vec<Value> {
        self.written(more, false)
    }

    pub fn write_last(&mut self, more: &str) -> Vec<Value> {
        self.written(more, true)
    }

    fn written(&mut self, more: &str, is_last: bool) -> Vec<Value> {
        let item = self.writing().unwrap();
        let written = item["text"].as_str().unwrap().to_owned();
        let text = json!(format!("{written}{more}"));
        item["text"] = text.clone();
        if is_last {
            item["status"] = json!("completed");
            item["completedAt"] = json!(at(0));
        }
        let item = item.clone();
        let mut messages = self.messages.iter_mut();
        let message = messages.find(|message| message["id"] == item["messageId"]);
        let message = message.unwrap();
        message["text"] = text;
        message["streaming"] = json!(!is_last);
        let message = message.clone();
        if !self.deltas {
            let message = self.told("message.updated", &message);
            return vec![message, self.told("turn-item.updated", &item)];
        }
        self.sequence += 1;
        vec![
            json!({"kind": "text-delta", "sequence": self.sequence, "target": "message",
            "id": item["messageId"],
            "mirrorItemId": item["id"], "offset": written.len(), "chunk": more, "occurredAt": at(0),
            "done": is_last}),
        ]
    }

    pub fn undo(&mut self) -> Option<Value> {
        let run = self.runs.iter().rposition(|run| !is_hidden(run))?;
        self.finish(run, "rolled_back")
    }
}

pub struct Staged {
    pub there: Arc<Mutex<There>>,
    pub fake: Fake,
}

impl Staged {
    pub async fn start(there: There) -> Self {
        let there = Arc::new(Mutex::new(there));
        let (asked, paged) = (there.clone(), there.clone());
        let fake = Fake::start_with_pages(
            move |tag, payload, id| {
                let mut there = asked.lock().unwrap();
                match tag {
                    SUBSCRIBE if payload["acceptBoundedSnapshot"] == true => {
                        id.clone_into(&mut there.stream);
                        there.unsent.clear();
                        there.windows += 1;
                        there.deltas = payload["acceptTextDeltas"] == true;
                        vec![chunk(id, vec![there.window()])]
                    }
                    SUBSCRIBE => {
                        there.wholes += 1;
                        let whole = chunk(id, vec![there.whole()]);
                        match there.held_whole.take() {
                            Some(held) => {
                                held.send(whole).unwrap();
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
                    "orchestration.subscribeShell" => vec![chunk(
                        id,
                        vec![json!({"kind": "snapshot", "snapshot": {"threads": [],
                            "projects": [{"id": "project", "workspaceRoot": "/repo"}]}})],
                    )],
                    _ => vec![ok(id, json!({}))],
                }
            },
            move |path| {
                let there = paged.lock().unwrap();
                let Some(asked) = &there.asked else {
                    return futures_util::future::ready(there.history(&path)).boxed();
                };
                let (answer, answered) = oneshot::channel();
                let page = None;
                let _ = asked.send(Asked { path, page, answer });
                async { answered.await.unwrap_or_default() }.boxed()
            },
        )
        .await;
        Self { there, fake }
    }

    pub fn change(&self, change: impl FnOnce(&mut There) -> Vec<Value>) {
        let mut there = self.there.lock().unwrap();
        for told in change(&mut there) {
            let told = chunk(&there.stream, vec![told]);
            there.unsent.push_back(told);
        }
    }

    pub fn send(&self, count: usize) {
        let mut there = self.there.lock().unwrap();
        let count = count.min(there.unsent.len());
        for told in there.unsent.drain(..count) {
            self.fake.answer(told);
        }
    }

    pub fn hold_pages(&self) -> mpsc::UnboundedReceiver<Asked> {
        let (asked, pages) = mpsc::unbounded_channel();
        self.there.lock().unwrap().asked = Some(asked);
        pages
    }

    pub fn read(&self, asked: &mut Asked) {
        let there = self.there.lock().unwrap();
        asked.page = Some(there.history(&asked.path));
    }

    pub fn answer(&self, mut asked: Asked) {
        if asked.page.is_none() {
            self.read(&mut asked);
        }
        let _ = asked.answer.send(asked.page.unwrap());
    }
}

pub fn act(there: &mut There, act: usize, some: usize) -> Vec<Value> {
    let shown = (0..there.runs.len()).filter(|run| !is_hidden(&there.runs[*run]));
    let shown: Vec<_> = shown.collect();
    let Some(&newest) = shown.last() else {
        return there.begin();
    };
    let run = shown[some % shown.len()];
    let running = there.own().filter(|item| item["status"] == "running");
    let running: Vec<Value> = running.map(|item| item["id"].clone()).collect();
    match act {
        0 => there.begin(),
        1 if some.is_multiple_of(3) => there.undo().into_iter().collect(),
        2 => vec![there.command(run, "running")],
        3 => vec![there.command(run, "completed")],
        4 => there.ask(run),
        5 | 6 if !running.is_empty() => {
            there.settle(&running[some % running.len()], some as i64 % 2)
        }
        7 => there.answer(run),
        9 if there.writing().is_some() && some.is_multiple_of(4) => {
            there.write_last(&format!("{some} "))
        }
        8 | 9 if there.writing().is_some() => there.write(&format!("{some} ")),
        _ => vec![there.command(newest, "completed")],
    }
}
