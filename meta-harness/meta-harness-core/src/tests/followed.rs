use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::FutureExt;
use serde_json::{Value, json};
use tokio::task::AbortHandle;
use tokio::time::Instant;

use super::fake_t3::{Fake, chunk, ok};
use super::thread::{RECORDS, SUBSCRIBE, delta, event, projection, run, written};
use crate::backlog;
use crate::event::AgentEvent;
use crate::service::followed::{Client, Followed};
use crate::t3;
use crate::thread::{
    ChatItem, Leaving, RESUME, Resumed, Snapshot, StreamPoint, Thread, ThreadEvent, Watching,
};

const ROOT: &str = "/repo";
const PATIENCE: Duration = Duration::from_secs(30);
const RESTING: usize = 3;
const TICK: Duration = Duration::from_millis(1);

struct StoppedClock(#[allow(dead_code)] std::sync::mpsc::Sender<()>);

impl StoppedClock {
    fn new() -> Self {
        tokio::time::pause();
        let (running, ended) = std::sync::mpsc::channel::<()>();
        tokio::task::spawn_blocking(move || ended.recv().is_err());
        Self(running)
    }
}

async fn settled(what: &str, mut done: impl FnMut() -> bool) {
    let start = std::time::Instant::now();
    while !done() {
        assert!(start.elapsed() < PATIENCE, "timed out waiting for {what}");
        tokio::task::yield_now().await;
    }
}

struct Served {
    projection: Value,
    sequence: u64,
    reads: Vec<String>,
}

#[derive(Clone)]
struct T3 {
    fake: Arc<Fake>,
    client: t3::Client,
    threads: Arc<Mutex<HashMap<String, Served>>>,
}

impl Served {
    fn snapshot(&self) -> Value {
        json!({"kind": "snapshot", "snapshotSequence": self.sequence,
            "projection": self.projection})
    }

    fn texts(&self) -> Vec<String> {
        let items = self.projection["turnItems"].as_array().unwrap();
        let text = |item: &Value| item["text"].as_str().unwrap().to_owned();
        items.iter().map(text).collect()
    }
}

impl T3 {
    async fn start(threads: usize) -> Self {
        let served: HashMap<_, _> = (0..threads)
            .map(|n| {
                let id = format!("thread-{n}");
                let mut projection = projection(json!({"runs": [run("r", 1, "running", "m")]}));
                projection["thread"]["id"] = json!(id);
                let served = Served {
                    projection,
                    sequence: 1,
                    reads: Vec::new(),
                };
                (id, served)
            })
            .collect();
        let threads = Arc::new(Mutex::new(served));
        let asked = threads.clone();
        let fake = Fake::start(move |tag, payload, id| {
            if tag == RECORDS {
                return vec![ok(id, json!({}))];
            }
            if tag != SUBSCRIBE {
                return Vec::new();
            }
            let mut threads = asked.lock().unwrap();
            let served = threads
                .get_mut(payload["threadId"].as_str().unwrap())
                .unwrap();
            served.reads.push(id.to_owned());
            vec![chunk(id, vec![served.snapshot()])]
        })
        .await;
        let client = fake.client().await;
        Self {
            fake: Arc::new(fake),
            client,
            threads,
        }
    }

    async fn open(&self, id: &str) -> Result<Thread, String> {
        Thread::follow(self.client.clone(), id.to_owned(), ROOT.to_owned()).await
    }

    fn reads(&self, id: &str) -> usize {
        let threads = self.threads.lock().unwrap();
        let reads = threads[id].reads.iter();
        reads.filter(|read| !self.fake.interrupts(read)).count()
    }

    fn tell(&self, id: &str, change: impl FnOnce(&mut Served, u64) -> Value) {
        let mut threads = self.threads.lock().unwrap();
        let served = threads.get_mut(id).unwrap();
        served.sequence += 1;
        let message = change(served, served.sequence);
        for read in &served.reads {
            if !self.fake.interrupts(read) {
                self.fake.answer(chunk(read, vec![message.clone()]));
            }
        }
    }

    fn write(&self, id: &str, text: &str) {
        self.tell(id, |served, sequence| {
            let items = served.projection["turnItems"].as_array_mut().unwrap();
            let item = written(&format!("item-{}", items.len()), "assistant_message", text);
            items.push(item.clone());
            event(sequence, "turn-item.updated", item)
        });
    }

    fn grow(&self, id: &str, more: &str) {
        self.tell(id, |served, sequence| {
            let items = served.projection["turnItems"].as_array_mut().unwrap();
            let Some(item) = items.last_mut() else {
                return event(sequence, "checkpoint.captured", json!({"id": "none"}));
            };
            let text = item["text"].as_str().unwrap().to_owned();
            item["text"] = json!(format!("{text}{more}"));
            let id = item["id"].as_str().unwrap();
            delta(sequence, "turn-item", id, text.len(), more)
        });
    }
}

struct View {
    watching: Watching,
    leaving: Leaving,
    events: backlog::Receiver<ThreadEvent>,
}

struct Shown {
    snapshot: Snapshot,
    point: StreamPoint,
    view: Option<View>,
}

impl Shown {
    fn take_in(&mut self, event: AgentEvent) {
        self.point.count += 1;
        let Snapshot {
            transcript,
            turns,
            activity,
            ..
        } = &mut self.snapshot;
        match event {
            AgentEvent::ItemStarted {
                turn,
                item,
                place,
                kind,
                detail,
                at_ms,
                attached,
            } => {
                assert!(transcript.iter().all(|known| known.id != item));
                transcript.push(ChatItem {
                    id: item,
                    turn,
                    kind,
                    detail,
                    text: String::new(),
                    status: None,
                    duration_ms: None,
                    at_ms,
                    attached,
                    place: Some(place),
                });
            }
            AgentEvent::ContentDelta { item, delta } => {
                let known = transcript.iter_mut().find(|known| known.id == item);
                known.expect("a known item grows").text += &delta;
            }
            AgentEvent::TurnsChanged {
                turns: changed,
                order,
            } => {
                turns.retain(|turn| changed.iter().all(|now| now.number != turn.number));
                turns.extend(changed);
                match order {
                    Some(order) => {
                        let place = |number| order.iter().position(|at| *at == number);
                        turns.retain(|turn| place(turn.number).is_some());
                        turns.sort_by_key(|turn| place(turn.number));
                    }
                    None => turns.sort_by_key(|turn| turn.number),
                }
            }
            AgentEvent::ActivityChanged { activity: now } => *activity = *now,
            _ => {}
        }
    }

    fn catch_up(&mut self) -> bool {
        while let Some(view) = &mut self.view {
            match view.events.recv().now_or_never() {
                Some(Some(told)) => self.take_in(told.event),
                Some(None) => self.view = None,
                None => break,
            }
        }
        self.view.is_some()
    }

    fn assert_same(&self, thread: &Thread, texts: &[String], when: &str) {
        let now = thread.snapshot();
        assert_eq!(self.snapshot.transcript, now.transcript, "{when}");
        assert_eq!(self.snapshot.turns, now.turns, "{when}");
        assert_eq!(self.snapshot.activity, now.activity, "{when}");
        let shown = self.snapshot.transcript.iter().map(|item| &item.text);
        assert!(shown.eq(texts), "{when}");
    }
}

struct Host {
    t3: T3,
    followed: Followed,
    tidy: AbortHandle,
}

impl Host {
    fn start(t3: T3) -> Self {
        let followed = Followed::default();
        let tidy = tokio::spawn(followed.clone().tidy()).abort_handle();
        Self { t3, followed, tidy }
    }

    async fn call(&self, id: &str) -> Thread {
        let open = self.t3.open(id);
        self.followed.thread(ROOT, id, open).await.unwrap()
    }

    async fn show(&self, id: &str, since: Option<&StreamPoint>) -> (Resumed, View) {
        let leaving = Leaving::default();
        let open = self.t3.open(id);
        let (thread, watching) = self
            .followed
            .watch(ROOT, id, leaving.clone(), open)
            .await
            .unwrap();
        let (resumed, events) = match since {
            Some(since) => thread.resume(since),
            None => {
                let (snapshot, events) = thread.subscribe();
                (Resumed::Snapshot(Box::new(snapshot)), events)
            }
        };
        let view = View {
            watching,
            leaving,
            events,
        };
        (resumed, view)
    }

    async fn watch(&self, id: &str) -> Shown {
        let (Resumed::Snapshot(snapshot), view) = self.show(id, None).await else {
            unreachable!()
        };
        Shown {
            point: snapshot.point.clone().unwrap(),
            snapshot: *snapshot,
            view: Some(view),
        }
    }

    async fn resume(&self, id: &str, shown: &mut Shown) -> bool {
        let (resumed, view) = self.show(id, Some(&shown.point)).await;
        shown.view = Some(view);
        match resumed {
            Resumed::Missed { events, point } => {
                events
                    .into_iter()
                    .for_each(|told| shown.take_in(told.event));
                assert_eq!(shown.point, point);
                true
            }
            Resumed::Snapshot(snapshot) => {
                shown.point = snapshot.point.clone().unwrap();
                shown.snapshot = *snapshot;
                false
            }
        }
    }

    fn held(&self) -> Vec<Thread> {
        self.followed.held()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.tidy.abort();
    }
}

fn leave(view: Option<View>) {
    let view = view.expect("the thread is watched");
    view.leaving.on_purpose();
    drop(view.watching);
}

async fn pass(time: Duration) {
    tokio::time::advance(time + TICK).await;
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

#[derive(Default)]
struct Seat {
    client: Option<Client>,
    shown: HashMap<String, Shown>,
}

impl Seat {
    fn cut(&mut self) {
        self.client = None;
        for shown in self.shown.values_mut() {
            shown.view = None;
        }
    }
}

struct Model {
    host: Host,
    seats: Vec<Seat>,
    lost: HashMap<String, Instant>,
    reread: HashSet<String>,
    resumes: usize,
    when: String,
}

impl Model {
    fn watched(&self, id: &str) -> bool {
        let views = |seat: &Seat| seat.shown.get(id).is_some_and(|shown| shown.view.is_some());
        self.seats.iter().any(views)
    }

    fn cut(&mut self, seat: usize) {
        for (id, shown) in &self.seats[seat].shown {
            if shown.view.is_some() {
                self.lost.insert(id.clone(), Instant::now());
            }
        }
        self.seats[seat].cut();
    }

    async fn come(&mut self, id: &str, seats: &[usize]) {
        let host = &self.host;
        let opened = host.t3.fake.payloads(SUBSCRIBE).len();
        let held = host.held().iter().any(|thread| thread.id() == id);
        let kept = held && (self.watched(id) || self.lost.contains_key(id));
        let shown = |at: &usize| self.seats[*at].shown.get(id);
        let returns = |at| shown(at).is_some_and(|shown| shown.view.is_none());
        if seats.iter().any(returns) {
            self.lost.remove(id);
        }
        if seats.iter().any(|at| returns(at) || shown(at).is_none()) {
            self.reread.remove(id);
        }
        let recorded = |thread: &Thread| (thread.id() == id).then(|| thread.recorded()).flatten();
        let stream = host.held().iter().find_map(recorded);
        let stream = stream.map(|point| point.stream);
        let any = !seats.is_empty();
        let resumes = self
            .seats
            .iter_mut()
            .enumerate()
            .filter(|(at, _)| seats.contains(at))
            .map(|(_, seat)| async {
                if seat.client.is_none() {
                    seat.client = Some(host.followed.join());
                }
                let Some(shown) = seat.shown.get_mut(id) else {
                    seat.shown.insert(id.to_owned(), host.watch(id).await);
                    return 0;
                };
                if shown.view.is_some() {
                    return 0;
                }
                let known = stream.as_ref() == Some(&shown.point.stream);
                assert_eq!(host.resume(id, shown).await, known);
                usize::from(known)
            });
        self.resumes += futures_util::future::join_all(resumes)
            .await
            .into_iter()
            .sum::<usize>();
        let opens = host.t3.fake.payloads(SUBSCRIBE).len() - opened;
        assert_eq!(opens, usize::from(!held && any), "{}", self.when);
        assert!(held || !kept, "{}", self.when);
    }

    async fn settle(&mut self) {
        let when = self.when.clone();
        self.lost.retain(|_, lost| Instant::now() < *lost + RESUME);
        loop {
            let sequences: HashMap<String, u64> = {
                let threads = self.host.t3.threads.lock().unwrap();
                let sequence = |(id, served): (&String, &Served)| (id.clone(), served.sequence);
                threads.iter().map(sequence).collect()
            };
            settled(&format!("the threads {when}"), || {
                let held = self.host.held();
                held.iter()
                    .all(|thread| thread.applied() == sequences[thread.id()])
            })
            .await;
            let mut ended = Vec::new();
            for (at, seat) in self.seats.iter_mut().enumerate() {
                for (id, shown) in &mut seat.shown {
                    if shown.view.is_some() && !shown.catch_up() {
                        self.lost.insert(id.clone(), Instant::now());
                        ended.push((id.clone(), at));
                    }
                }
            }
            if ended.is_empty() {
                break;
            }
            for (id, at) in ended {
                self.come(&id, &[at]).await;
            }
        }
        let clients = self.seats.iter().filter(|seat| seat.client.is_some());
        let resting = if clients.count() == 0 { 0 } else { RESTING };
        let watched: HashSet<_> = (0..THREADS)
            .map(|n| format!("thread-{n}"))
            .filter(|id| self.watched(id))
            .collect();
        settled(&format!("nothing more than needed {when}"), || {
            let held = self.host.held();
            let ids: HashSet<_> = held.iter().map(|thread| thread.id()).collect();
            let rests = |id: &&str| !watched.contains(*id) && !self.lost.contains_key(*id);
            let needed = watched.iter().chain(self.lost.keys());
            ids.len() == held.len()
                && needed.clone().all(|id| ids.contains(id.as_str()))
                && ids.iter().copied().filter(|id| rests(id)).count() <= resting
                && (0..THREADS).all(|n| {
                    let id = format!("thread-{n}");
                    self.host.t3.reads(&id) == usize::from(ids.contains(id.as_str()))
                })
                && held.iter().all(|thread| {
                    let records = !rests(&thread.id()) && !self.reread.contains(thread.id());
                    thread.recorded().is_some() == records
                })
        })
        .await;
        let held = self.host.held();
        let threads = self.host.t3.threads.lock().unwrap();
        for seat in &self.seats {
            for (id, shown) in seat.shown.iter().filter(|(_, shown)| shown.view.is_some()) {
                let thread = held.iter().find(|thread| thread.id() == id).unwrap();
                shown.assert_same(thread, &threads[id].texts(), &format!("{id} {when}"));
            }
        }
    }
}

const THREADS: usize = 5;
const SEATS: usize = 4;

#[tokio::test]
async fn whatever_connections_do_a_client_shows_the_thread_as_it_is_and_nothing_stays_too_long() {
    let _clock = StoppedClock::new();
    let mut resumes = 0;
    for seed in 1..=100_u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut model = Model {
            host: Host::start(T3::start(THREADS).await),
            seats: (0..SEATS).map(|_| Seat::default()).collect(),
            lost: HashMap::new(),
            reread: HashSet::new(),
            resumes: 0,
            when: String::new(),
        };
        for step in 0..100 {
            let id = format!("thread-{}", dice.roll(THREADS));
            let seat = dice.roll(SEATS);
            let action = dice.roll(12);
            model.when = format!("in seed {seed}, step {step}, action {action} on {id}, {seat}");
            match action {
                0..=2 => {
                    let seats: Vec<_> = (0..SEATS).filter(|_| dice.roll(2) == 0).collect();
                    model.come(&id, &seats).await;
                }
                3 => {
                    let Some(shown) = model.seats[seat].shown.get_mut(&id) else {
                        continue;
                    };
                    if let Some(view) = shown.view.take() {
                        leave(Some(view));
                    }
                }
                4 => model.cut(seat),
                5 => (0..SEATS).for_each(|seat| model.cut(seat)),
                6 => {
                    (0..SEATS).for_each(|seat| model.cut(seat));
                    model.host = Host::start(model.host.t3.clone());
                    model.lost.clear();
                    model.reread.clear();
                }
                7 => {
                    model.host.t3.tell(&id, |served, _| served.snapshot());
                    model.reread.insert(id);
                }
                8 => {
                    let time = [1, 1, 60, 299, 300][dice.roll(5)];
                    pass(Duration::from_secs(time)).await;
                }
                9 if model.seats[seat].client.is_some() => {
                    model.host.call(&id).await;
                }
                10 => model.host.t3.write(&id, &format!("{step} ")),
                _ => (0..dice.roll(40)).for_each(|n| model.host.t3.grow(&id, &format!("{n} "))),
            }
            if dice.roll(3) > 0 {
                model.settle().await;
            }
        }
        model.when = format!("in seed {seed} at the end");
        (0..SEATS).for_each(|seat| model.cut(seat));
        model.settle().await;
        pass(RESUME).await;
        model.settle().await;
        assert!(model.host.held().is_empty(), "{}", model.when);
        resumes += model.resumes;
    }
    assert!(resumes > 300, "{resumes} came back for what they missed");
}

#[tokio::test]
async fn a_failed_open_or_an_ended_thread_makes_way_for_the_next_one() {
    let t3 = T3::start(1).await;
    let host = Host::start(t3.clone());
    let _client = host.followed.join();
    let failing = async { Err("T3 is away".to_owned()) };
    let failed = host.followed.thread(ROOT, "thread-0", failing).await;
    assert!(failed.is_err());
    let ended = host.call("thread-0").await;
    let read = t3.threads.lock().unwrap()["thread-0"].reads[0].clone();
    t3.fake.answer(ok(&read, json!({})));
    settled("the end of the thread", || ended.ended()).await;
    let again = t3.open("thread-0").await.unwrap();
    host.followed.keep(again, |_| ());
    let held = host.held();
    assert_eq!((held.len(), held[0].ended()), (1, false));
}
