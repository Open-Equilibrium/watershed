use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::timeout;

use super::fake_t3::{Fake, ok};
use super::linked::{HISTORY, LINKED, parent, row};
use super::thread::event;
use super::within;
use crate::event::{AgentEvent, ItemStatus};
use crate::thread::Thread;
use crate::thread::linked::{Limits, LinkedThreadFrames};
use crate::{EarlierTurns, LinkedThreadFrame, LinkedThreadProblem, Turn};

const SEEDS: std::ops::Range<u64> = 0..40;
const RARE: [u64; 2] = [143, 162];
const STEPS: u64 = 60;
const APART: u64 = 1_000;
const LONG: usize = 1_200;
const SOON: Duration = Duration::from_secs(3);
const TINY: Limits = Limits {
    retry: Duration::from_millis(20),
    items: 14,
    bytes: 10_000,
};

pub(super) struct Chance(pub u64);

impl Chance {
    pub fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((mixed ^ (mixed >> 31)) % end as u64) as usize
    }
}

#[derive(Clone, Default)]
struct There {
    sequence: u64,
    sent: u64,
    markers: u64,
    title: String,
    runs: Vec<Value>,
    items: Vec<Value>,
    requests: Vec<Value>,
    checkpoints: Vec<Value>,
    unsent: VecDeque<Value>,
}

impl There {
    fn tell(&mut self, kind: &str, record: Value) {
        self.sequence += APART;
        self.unsent.push_back(event(self.sequence, kind, record));
    }

    fn mark(&mut self) {
        self.markers += 1;
        self.title = format!("At {}", self.markers);
    }

    fn start(&mut self) {
        let ordinal = self.runs.len() + 1;
        if ordinal > 1 {
            self.set_run(ordinal - 2, "completed");
        }
        let run = json!({"id": format!("r{ordinal}"), "ordinal": ordinal, "status": "running",
            "userMessageId": "m", "startedAt": null, "completedAt": null});
        self.runs.push(run.clone());
        self.tell("run.created", run);
        self.add("user_message", 0);
    }

    fn set_run(&mut self, at: usize, status: &str) {
        self.runs[at]["status"] = json!(status);
        self.tell("run.updated", self.runs[at].clone());
    }

    fn add(&mut self, kind: &str, padding: usize) {
        let ordinal = self.items.len() + 1;
        let id = format!("i{ordinal}{}", "y".repeat(padding));
        let mut item = json!({"id": id, "threadId": "there", "type": kind, "ordinal": ordinal,
            "runId": self.runs.last().unwrap()["id"], "text": format!("{ordinal}:"), "status": "running"});
        if kind == "user_message" {
            item["status"] = json!("completed");
            item["inputIntent"] = json!("turn_start");
            item["createdBy"] = json!("user");
        }
        if kind == "approval_request" {
            let request = json!({"id": format!("q{ordinal}"), "status": "pending"});
            item["requestId"] = request["id"].clone();
            item["requestKind"] = json!("command");
            self.requests.push(request.clone());
            self.tell("runtime-request.updated", request);
        }
        self.items.push(item.clone());
        self.tell("turn-item.updated", item);
    }

    fn grow(&mut self, at: usize, by: usize, ends: bool) {
        let item = &mut self.items[at];
        let text = item["text"].as_str().unwrap();
        if item["status"] != "running" || text.len() > 2 * LONG {
            return;
        }
        let by = if item["type"] == "approval_request" {
            1
        } else {
            by
        };
        item["text"] = json!(text.to_owned() + &"x".repeat(by));
        if ends {
            item["status"] = json!("completed");
        }
        let item = item.clone();
        let open = |request: &&mut Value| ends && request["id"] == item["requestId"];
        if let Some(request) = self.requests.iter_mut().find(open) {
            request["status"] = json!("resolved");
            let request = request.clone();
            self.tell("runtime-request.updated", request);
        }
        self.tell("turn-item.updated", item);
    }

    fn window(&mut self, items: usize) -> Value {
        self.mark();
        self.unsent.clear();
        self.sent = self.sequence;
        let from = self.items.len().saturating_sub(items);
        json!({"kind": "snapshot", "snapshotSequence": self.sequence, "snapshotHash": "h".repeat(300),
            "hasMoreHistory": from > 0, "historyCursor": (from > 0).then(|| from.to_string()),
            "latestLocalTurnOrdinal": self.items.len(),
            "projection": {"thread": {"id": "there", "title": self.title}, "runs": self.runs,
                "runtimeRequests": self.requests, "turnItems": self.items[from..],
                "checkpoints": self.checkpoints}})
    }

    fn page(&self, cursor: &str, items: usize) -> Value {
        let to: usize = cursor.parse().unwrap();
        let from = to.saturating_sub(items);
        let rows = self.items[from..to].iter();
        let rows: Vec<_> = rows.map(|item| row("local", item.clone())).collect();
        json!({"snapshotSequence": self.sequence, "hasMoreHistory": from > 0,
            "nextCursor": (from > 0).then(|| from.to_string()), "items": rows})
    }

    fn must_stay(&self) -> usize {
        let open =
            |item: &&Value| item["type"] == "approval_request" && item["status"] == "running";
        let open: Vec<_> = self.items.iter().filter(open).collect();
        json!([self.runs, self.requests, self.checkpoints, open])
            .to_string()
            .len()
    }

    fn text(&self, shown: &str) -> &str {
        self.items[place(shown) - 1]["text"].as_str().unwrap()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Shown {
    pub title: String,
    pub transcript: Vec<(u64, String, Option<ItemStatus>)>,
    places: HashMap<u64, u64>,
    turns: Vec<Turn>,
    requests: Vec<String>,
    earlier: Option<EarlierTurns>,
    problem: Option<LinkedThreadProblem>,
}

impl Shown {
    fn too_large(&self) -> bool {
        self.problem == Some(LinkedThreadProblem::TooLarge)
    }

    fn loading(&self) -> bool {
        self.earlier == Some(EarlierTurns::Loading)
    }

    pub fn take(&mut self, frame: LinkedThreadFrame) {
        match frame {
            LinkedThreadFrame::View(view) => {
                let transcript = view.snapshot.transcript.into_iter();
                let placed = transcript.clone();
                let next = Self {
                    places: placed
                        .filter_map(|item| Some((item.id.0, item.place?)))
                        .collect(),
                    title: view.title,
                    transcript: transcript
                        .map(|item| (item.id.0, item.text, item.status))
                        .collect(),
                    turns: view.snapshot.turns,
                    requests: view.snapshot.requests.into_iter().map(|r| r.id.0).collect(),
                    earlier: Some(view.earlier),
                    problem: None,
                };
                let before = std::mem::replace(self, next).transcript;
                let before: HashMap<_, _> = before.iter().map(|it| (it.0, it.1.len())).collect();
                for (id, text, _) in &self.transcript {
                    let older = before.get(id).is_some_and(|before| text.len() < *before);
                    assert!(!older, "an older text replaced a newer one: {text}");
                }
            }
            LinkedThreadFrame::Title(title) => self.title = title,
            LinkedThreadFrame::Turns(turns) => self.turns = turns,
            LinkedThreadFrame::Earlier(earlier) => self.earlier = Some(earlier),
            LinkedThreadFrame::Failure(failure) => self.problem = failure.map(|f| f.problem),
            LinkedThreadFrame::Event(change) => self.apply(change.event),
        }
    }

    fn held(&mut self, id: u64) -> Option<&mut (u64, String, Option<ItemStatus>)> {
        self.transcript.iter_mut().find(|held| held.0 == id)
    }

    fn apply(&mut self, event: AgentEvent) {
        match event {
            AgentEvent::ItemStarted {
                item, place: new, ..
            } => {
                self.places.insert(item.0, new);
                let is_later = |held: &(u64, _, _)| self.places.get(&held.0) > Some(&new);
                let later = self.transcript.iter().position(is_later);
                let place = later.unwrap_or(self.transcript.len());
                let started = (item.0, String::new(), None);
                self.transcript.insert(place, started);
            }
            AgentEvent::ContentDelta { item, delta } => {
                if let Some(held) = self.held(item.0) {
                    held.1 += &delta;
                }
            }
            AgentEvent::ItemCompleted {
                item, text, status, ..
            } => {
                if let Some(held) = self.held(item.0) {
                    assert!(text.len() >= held.1.len(), "{text} replaced {}", held.1);
                    (held.1, held.2) = (text, Some(status));
                }
            }
            AgentEvent::RequestOpened { request } => self.requests.push(request.id.0),
            AgentEvent::RequestResolved { request } => {
                self.requests.retain(|open| *open != request.0);
            }
            _ => {}
        }
    }
}

fn place(text: &str) -> usize {
    text.split(':').next().unwrap().parse().unwrap()
}

struct Viewer {
    frames: LinkedThreadFrames,
    shown: Shown,
    asleep: bool,
}

impl Viewer {
    fn new(thread: &Thread, through: Option<String>) -> Self {
        let frames = thread.linked_thread_within("studio", "there", through, TINY);
        Self {
            frames: frames.unwrap(),
            shown: Shown::default(),
            asleep: false,
        }
    }

    async fn until(&mut self, what: &str, done: impl Fn(&Shown) -> bool) {
        while !done(&self.shown) {
            let next = timeout(SOON, self.frames.recv()).await;
            let next = next.unwrap_or_else(|_| panic!("{what} is not told: {:?}", self.shown));
            self.shown.take(next.expect("the reader goes on"));
        }
    }
}

struct Model {
    fake: Fake,
    thread: Thread,
    there: There,
    chance: Chance,
    viewers: Vec<Viewer>,
    windows: usize,
    pages: usize,
    page: Option<(String, String)>,
    asked: There,
    past: There,
}

impl Model {
    async fn new(seed: u64) -> Self {
        let (fake, thread) =
            parent(|tag, _, _| matches!(tag, LINKED | HISTORY).then(Vec::new)).await;
        let (mut there, mut chance) = (There::default(), Chance(seed));
        there.start();
        for _ in 0..chance.below(30) {
            there.add("assistant_message", [0, 0, 0, 300][chance.below(4)]);
            if chance.below(6) == 0 {
                there.start();
            }
        }
        Self {
            fake,
            thread,
            there,
            chance,
            viewers: Vec::new(),
            windows: 0,
            pages: 0,
            page: None,
            asked: There::default(),
            past: There::default(),
        }
    }

    fn follow(&mut self) {
        let at = self.chance.below(4 * self.there.items.len());
        let through = self.there.items.get(at);
        let through = through.map(|item| item["id"].as_str().unwrap().to_owned());
        self.viewers.push(Viewer::new(&self.thread, through));
    }

    fn window(&mut self) {
        let items = 1 + self.chance.below(8);
        let window = self.there.window(items);
        self.fake.push(LINKED, vec![window]);
    }

    async fn restart(&mut self) {
        self.there.checkpoints.clear();
        self.page = None;
        self.follow();
        self.windows += 1;
        self.fake.received(LINKED, self.windows).await;
        self.window();
        let title = self.there.title.clone();
        for viewer in &mut self.viewers {
            viewer.asleep = false;
            viewer
                .until("a new window", |shown| shown.title == title)
                .await;
        }
        self.requested().await;
    }

    fn edge(&self) -> usize {
        let shown = self.viewers[0].shown.transcript.first();
        let first = shown.map_or(self.there.items.len(), |(_, text, _)| place(text) - 1);
        first.max(1)
    }

    fn change(&mut self) {
        let items = self.there.items.len();
        match self.chance.below(24) {
            0..=2 => {
                let padding = if self.chance.below(5) == 0 { 500 } else { 0 };
                self.there.add("assistant_message", padding);
            }
            3 if self.chance.below(2) == 0 => self.there.start(),
            4 => self.there.add("approval_request", 0),
            5..=12 => {
                let end = [items, items, self.edge()][self.chance.below(3)];
                let recent = [end, end.min(4)][self.chance.below(2)];
                let at = end - 1 - self.chance.below(recent);
                let by = [20, 60, LONG][self.chance.below(3)];
                self.there.grow(at, by, self.chance.below(6) == 0);
            }
            13..=14 => {
                let of = &self.there.items[self.edge() - 1]["runId"];
                let edge = self.there.runs.iter().position(|run| run["id"] == *of);
                let any = self.chance.below(self.there.runs.len());
                let at = [any, edge.unwrap()][self.chance.below(2)];
                let status = ["running", "completed"][self.chance.below(2)];
                self.there.set_run(at, status);
            }
            15 => {
                let id = format!("k{}", self.there.checkpoints.len());
                let checkpoint = json!({"id": id, "runId": "r1", "note": "z".repeat(2 * LONG)});
                self.there.checkpoints.push(checkpoint.clone());
                self.there.tell("checkpoint.captured", checkpoint);
            }
            16 => self.window(),
            17 if self.viewers.len() < 4 => self.follow(),
            18 if self.viewers.len() > 1 => drop(self.viewers.remove(0)),
            19 => {
                let at = self.chance.below(self.viewers.len());
                self.viewers[at].asleep ^= true;
            }
            _ => self
                .thread
                .linked_thread_earlier("studio", "there")
                .unwrap(),
        }
        self.viewers[0].asleep = false;
    }

    async fn step(&mut self) {
        if self.chance.below(8) == 0 {
            self.past = self.there.clone();
        }
        self.change();
        let waiting = self.there.unsent.len();
        if self.chance.below(2) > 0 && waiting > 0 {
            let count = 1 + self.chance.below(waiting);
            for change in self.there.unsent.drain(..count) {
                self.there.sent = change["sequence"].as_u64().unwrap();
                self.fake.push(LINKED, vec![change]);
            }
        }
        self.meet().await;
        self.requested().await;
        if self.chance.below(5) == 0 {
            self.answer().await;
        }
        if self.viewers[0].shown.too_large() {
            for viewer in &mut self.viewers {
                viewer
                    .until("the end", |shown| shown.too_large() && !shown.loading())
                    .await;
                let earlier = viewer.shown.earlier;
                assert_eq!(earlier, Some(EarlierTurns::Full), "the gap is hidden");
            }
            let must_stay = self.there.must_stay();
            assert!(
                must_stay > TINY.bytes / 3,
                "{must_stay} bytes are no reason to end"
            );
            return self.restart().await;
        }
        self.compare().await;
    }

    async fn meet(&mut self) {
        self.there.mark();
        self.there.sent += 1;
        let title = self.there.title.clone();
        let renamed = json!({"id": "there", "title": title});
        let marker = event(self.there.sent, "thread.updated", renamed);
        self.fake.push(LINKED, vec![marker]);
        for viewer in self.viewers.iter_mut().filter(|viewer| !viewer.asleep) {
            viewer
                .until("a new title", |shown| {
                    shown.title == title || shown.too_large()
                })
                .await;
        }
    }

    async fn requested(&mut self) {
        let shown = &self.viewers[0].shown;
        if self.page.is_none() && shown.loading() && !shown.too_large() {
            let request = self.fake.received(HISTORY, self.pages + 1);
            let request = timeout(SOON, request).await;
            request.expect("a viewer stays on loading without a page on its way");
        }
        let payloads = self.fake.payloads(HISTORY);
        if payloads.len() > self.pages {
            self.pages = payloads.len();
            let cursor = payloads.last().unwrap()["cursor"].as_str().unwrap();
            self.page = Some((self.fake.request_id(HISTORY), cursor.to_owned()));
            self.asked = self.there.clone();
        }
    }

    async fn answer(&mut self) {
        let Some((request, cursor)) = self.page.take() else {
            return;
        };
        let read = match self.chance.below(8) {
            0 => None,
            1..=2 if self.past.items.len() >= cursor.parse().unwrap() => Some(&self.past),
            1..=4 => Some(&self.asked),
            _ => Some(&self.there),
        };
        let items = 1 + self.chance.below(5);
        let page = read.map_or(json!({"items": []}), |there| there.page(&cursor, items));
        let rows = page["items"].as_array().unwrap().iter();
        let rows = rows.map(|row| row["item"]["text"].as_str().unwrap().to_owned());
        let rows: HashMap<_, _> = rows.map(|text| (place(&text), text)).collect();
        let viewer = &mut self.viewers[0];
        let held = viewer.shown.transcript.iter();
        let held: Vec<_> = held.map(|(_, text, _)| place(text)).collect();
        self.fake.answer(ok(&request, page));
        within("what comes of the page", async {
            while viewer.shown.loading()
                && !viewer.shown.too_large()
                && self.fake.payloads(HISTORY).len() == self.pages
            {
                let next = timeout(Duration::from_millis(5), viewer.frames.recv()).await;
                if let Ok(Some(frame)) = next {
                    viewer.shown.take(frame);
                }
            }
        })
        .await;
        self.meet().await;
        let shown = &self.viewers[0].shown;
        if shown.earlier != Some(EarlierTurns::Failed) {
            for (_, text, _) in &shown.transcript {
                let read = rows
                    .get(&place(text))
                    .filter(|_| !held.contains(&place(text)));
                let older = read.is_some_and(|read| read.len() > text.len());
                assert!(!older, "an older update replaced what a page told: {text}");
            }
        }
        self.requested().await;
    }

    async fn compare(&mut self) {
        let mut fresh = Viewer::new(&self.thread, None);
        fresh.until("a view", |shown| shown.earlier.is_some()).await;
        self.viewers.push(fresh);
        self.meet().await;
        let mut fresh = self.viewers.pop().unwrap().shown;
        let sent = self.there.unsent.is_empty();
        let ordered = fresh
            .transcript
            .is_sorted_by_key(|(_, text, _)| place(text));
        assert!(ordered, "{:?}", fresh.transcript);
        for (_, text, _) in &fresh.transcript {
            let now = self.there.text(text);
            assert!(
                now == text || !sent && now.starts_with(text),
                "{text} is not {now}"
            );
        }
        if sent {
            let items = self.there.items.len();
            let newest = &fresh.transcript.last().unwrap().1;
            assert!(newest.starts_with(&format!("{items}:")), "{newest}");
            let whole = fresh.earlier == Some(EarlierTurns::None);
            assert!(!whole || fresh.transcript.len() == items, "a gap is hidden");
        }
        fresh.requests.sort();
        for viewer in self.viewers.iter_mut().filter(|viewer| !viewer.asleep) {
            viewer.shown.requests.sort();
            assert_eq!(viewer.shown, fresh, "an open viewer, then a fresh one");
        }
        self.requested().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_view_of_a_linked_thread_shows_its_newest_state_whatever_the_host_sends() {
    let mut failed = Vec::new();
    for seed in SEEDS.chain(RARE) {
        let ran = tokio::spawn(async move {
            let mut model = Model::new(seed).await;
            model.restart().await;
            for _ in 0..STEPS {
                model.step().await;
            }
        });
        if ran.await.is_err() {
            failed.push(seed);
        }
    }
    assert!(failed.is_empty(), "failed with the seeds {failed:?}");
}
