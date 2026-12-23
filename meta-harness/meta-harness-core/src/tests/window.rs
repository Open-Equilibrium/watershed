use std::time::Duration;

use futures_util::FutureExt;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::linked_model::Chance;
use super::thread::attach;
use super::{until, within};
use crate::backlog;
use crate::event::{AgentEvent, PendingRequest};
use crate::harness::fake_t3::chunk;
use crate::harness::there::{Asked, SETUP, Staged, TURN, There, WINDOW, act, at, is_hidden};
use crate::harness::{SUBSCRIBE, run};
use crate::service::sets::{set_missing, tell_missing};
use crate::thread::{EarlierItems, Reach, Snapshot, Thread, ThreadActivity, ThreadEvent, Turn};
use crate::{ChatItem, ItemId};

struct Host {
    t3: Staged,
    thread: Thread,
}

impl std::ops::Deref for Host {
    type Target = Staged;

    fn deref(&self) -> &Staged {
        &self.t3
    }
}

impl Host {
    async fn open(there: There) -> Self {
        let host = Self::attach(there).await;
        host.settled().await;
        host
    }

    async fn attach(there: There) -> Self {
        let t3 = Staged::start(there).await;
        let thread = attach(&t3.fake).await;
        Self { t3, thread }
    }

    async fn settled(&self) {
        let (sequence, prompts) = {
            let there = self.there.lock().unwrap();
            let shown = there.runs.iter().filter(|run| !is_hidden(run));
            (there.sequence, shown.count())
        };
        until(format!("event {sequence} and the older messages"), || {
            let turns = self.thread.snapshot().turns;
            let known = turns.iter().filter(|turn| !turn.prompt.is_empty());
            self.thread.applied() == sequence
                && self.thread.is_recalled()
                && known.count() == prompts
        })
        .await;
    }

    async fn tell(&self, change: impl FnOnce(&mut There) -> Vec<Value>) {
        self.change(change);
        self.send(usize::MAX);
        self.settled().await;
    }

    async fn complete(&self) -> Snapshot {
        let whole = self.thread.snapshot_through(&Reach::Start);
        within("the whole thread", whole).await.unwrap()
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

struct View {
    item: ChatItem,
    read_at: u64,
}

type Opening = JoinHandle<Result<(Snapshot, backlog::Receiver<ThreadEvent>), String>>;

#[derive(Default)]
struct Client {
    views: Vec<View>,
    turns: Vec<Turn>,
    requests: Vec<PendingRequest>,
    activity: ThreadActivity,
    sequence: u64,
    cursor: Option<String>,
    start: Option<u64>,
    reach: Reach,
    events: Option<backlog::Receiver<ThreadEvent>>,
    opening: Option<Opening>,
    page: Option<JoinHandle<Result<EarlierItems, String>>>,
    late: Vec<ThreadEvent>,
    reload: Option<JoinHandle<Result<Snapshot, String>>>,
    reloads_again: bool,
    held: Vec<ThreadEvent>,
}

async fn finished<T>(task: &mut Option<JoinHandle<Result<T, String>>>, wait: bool) -> Option<T> {
    if !wait && !task.as_ref()?.is_finished() {
        return None;
    }
    let done = within("an answer", task.take()?).await;
    Some(done.unwrap().unwrap())
}

impl Client {
    fn open(&mut self, host: &Host) {
        let (thread, reach) = (host.thread.clone(), self.reach.clone());
        self.events = None;
        self.opening = Some(tokio::spawn(async move {
            thread.subscribe_through(&reach).await
        }));
    }

    fn restore(&mut self, snapshot: Snapshot) {
        let items = snapshot.transcript.into_iter();
        self.views = items.map(|item| View { item, read_at: 0 }).collect();
        (self.turns, self.requests) = (snapshot.turns, snapshot.requests);
        (self.activity, self.sequence) = (snapshot.activity, snapshot.sequence);
        (self.cursor, self.start) = (snapshot.earlier, snapshot.start);
        (self.page, self.late) = (None, Vec::new());
    }

    fn read_page(&mut self, host: &Host) {
        if self.page.is_none()
            && self.opening.is_none()
            && self.reload.is_none()
            && let Some(cursor) = self.cursor.clone()
        {
            let thread = host.thread.clone();
            self.page = Some(tokio::spawn(
                async move { Ok(thread.earlier(&cursor).await?.0) },
            ));
        }
    }

    fn reload(&mut self, host: &Host) {
        if self.reload.is_some() {
            self.reloads_again = true;
            return;
        }
        let (thread, reach) = (host.thread.clone(), self.reach.clone());
        self.reload = Some(tokio::spawn(async move {
            thread.snapshot_through(&reach).await
        }));
    }

    fn drop_pages(&mut self, host: &Host) {
        self.reach = Reach::Window;
        self.page = None;
        self.reload(host);
    }

    async fn take_answers(&mut self, host: &Host, wait: bool) {
        if let Some((snapshot, events)) = finished(&mut self.opening, wait).await {
            (self.reload, self.reloads_again) = (None, false);
            self.held.clear();
            self.restore(snapshot);
            self.events = Some(events);
        }
        if let Some(snapshot) = finished(&mut self.reload, wait).await {
            let sequence = snapshot.sequence;
            self.restore(snapshot);
            for event in std::mem::take(&mut self.held) {
                if event.sequence > sequence {
                    self.take_in(host, event);
                }
            }
            if std::mem::take(&mut self.reloads_again) {
                self.reload(host);
            }
        }
        if let Some(page) = finished(&mut self.page, wait).await {
            self.reach = page.from.unwrap_or(self.reach.clone());
            let known = |item: &ChatItem| self.views.iter().any(|view| view.item.id == item.id);
            let unknown = page.items.into_iter().filter(|item| !known(item));
            let read_at = page.sequence;
            let views: Vec<_> = unknown.map(|item| View { item, read_at }).collect();
            self.views.splice(..0, views);
            (self.cursor, self.start) = (page.cursor, page.start);
            for event in std::mem::take(&mut self.late) {
                if event.sequence > read_at {
                    self.take_in(host, event);
                }
            }
        }
        if self.views.is_empty() {
            self.read_page(host);
        }
    }

    fn catch_up(&mut self, host: &Host, count: usize) {
        for _ in 0..count {
            match self
                .events
                .as_mut()
                .map(|events| events.recv().now_or_never())
            {
                Some(Some(Some(told))) => self.receive(host, told),
                Some(Some(None)) => self.open(host),
                Some(None) | None => return,
            }
        }
    }

    fn receive(&mut self, host: &Host, told: ThreadEvent) {
        if self.reload.is_some() && told.event != AgentEvent::RolledBack {
            self.held.push(told);
        } else {
            self.take_in(host, told);
        }
    }

    fn is_unread(&self, event: &AgentEvent) -> bool {
        let (item, place) = match event {
            AgentEvent::ItemStarted { item, place, .. } => (item, Some(place)),
            AgentEvent::ItemUpdated { item, .. }
            | AgentEvent::ContentDelta { item, .. }
            | AgentEvent::ItemCompleted { item, .. } => (item, None),
            _ => return false,
        };
        !self.views.iter().any(|view| view.item.id == *item)
            && place.is_none_or(|place| Some(*place) < self.start)
    }

    fn take_in(&mut self, host: &Host, told: ThreadEvent) {
        if told.event == AgentEvent::RolledBack {
            return self.reload(host);
        }
        if told.sequence <= self.sequence {
            return;
        }
        if self.is_unread(&told.event) {
            if self.page.is_some() {
                self.late.push(told);
            }
            return;
        }
        let sequence = told.sequence;
        let mut views = self.views.iter_mut();
        let mut view = move |id: ItemId| {
            let view = views.find(|view| view.item.id == id && sequence > view.read_at);
            view.map(|view| &mut view.item)
        };
        match told.event {
            AgentEvent::ItemStarted {
                turn,
                item,
                place,
                kind,
                detail,
                at_ms,
                attached,
            } => {
                let known = self.views.iter().find(|view| view.item.id == item);
                if let Some(view) = known {
                    assert!(sequence <= view.read_at, "{item:?} started twice");
                    return;
                }
                let item = ChatItem {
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
                };
                let is_later = |view: &View| view.item.place > Some(place);
                let later = self.views.iter().position(is_later);
                let at = later.unwrap_or(self.views.len());
                self.views.insert(at, View { item, read_at: 0 });
            }
            AgentEvent::ItemUpdated {
                item,
                detail,
                attached,
            } => {
                if let Some(item) = view(item) {
                    (item.detail, item.attached) = (detail, attached);
                }
            }
            AgentEvent::ContentDelta { item, delta } => {
                if let Some(item) = view(item) {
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
                if let Some(item) = view(item) {
                    (item.text, item.status) = (text, Some(status));
                    (item.duration_ms, item.at_ms) = (duration_ms, at_ms);
                    item.attached = attached;
                }
            }
            AgentEvent::TurnsChanged { turns, order } => {
                for turn in turns {
                    match self.turns.iter_mut().find(|old| old.number == turn.number) {
                        Some(old) => *old = turn,
                        None => self.turns.push(turn),
                    }
                }
                if let Some(order) = order {
                    let mut old = std::mem::take(&mut self.turns);
                    let turn =
                        |number| Some(old.remove(old.iter().position(|t| t.number == number)?));
                    self.turns = order.into_iter().filter_map(turn).collect();
                }
            }
            AgentEvent::ActivityChanged { activity } => self.activity = *activity,
            AgentEvent::RequestOpened { request } => {
                self.requests.retain(|asked| asked.id != request.id);
                self.requests.push(request);
            }
            AgentEvent::RequestResolved { request } => {
                self.requests.retain(|asked| asked.id != request);
            }
            _ => {}
        }
    }

    fn is_waiting(&self) -> bool {
        self.opening.is_some() || self.page.is_some() || self.reload.is_some()
    }

    fn assert_true(&self, whole: &Snapshot, when: &str) {
        let shown: Vec<_> = self.views.iter().map(|view| view.item.clone()).collect();
        let now = in_order(Snapshot {
            sequence: whole.sequence,
            transcript: shown,
            turns: self.turns.clone(),
            requests: self.requests.clone(),
            activity: self.activity.clone(),
            ..whole.clone()
        });
        let start = self.cursor.as_ref().map(|cursor| cursor.parse::<u64>());
        let start = start.map_or(0, Result::unwrap);
        let mut all = whole.transcript.iter().zip(1..);
        let from = all.position(|(item, at)| item.place.unwrap_or(at) >= start);
        let all = &whole.transcript[from.unwrap_or(whole.transcript.len())..];
        for (shown, item) in now.transcript.iter().zip(all) {
            assert_eq!(shown, item, "{when}");
        }
        assert_eq!(now.transcript.len(), all.len(), "{when}");
        assert_eq!(now.turns, whole.turns, "{when}");
        let asked = |asked: &[PendingRequest]| -> Vec<_> {
            asked
                .iter()
                .map(|asked| (asked.id.clone(), asked.turn))
                .collect()
        };
        assert_eq!(asked(&now.requests), asked(&whole.requests), "{when}");
        assert_eq!(now.activity, whole.activity, "{when}");
    }
}

fn in_order(mut snapshot: Snapshot) -> Snapshot {
    let requests = &mut snapshot.requests;
    requests.sort_by(|one, other| one.id.0.cmp(&other.id.0));
    let tasks = &mut snapshot.activity.background;
    tasks.sort_by(|one, other| one.id.cmp(&other.id));
    snapshot
}

async fn assert_same(host: &Host, when: &str) -> Snapshot {
    let there = host.unwindowed().await;
    let then = in_order(there.thread.snapshot());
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
    assert_eq!(now.activity, then.activity, "{when}");
    assert_eq!(now.turns, then.turns, "{when}");
    let (statistics, record) = (host.thread.statistics(), host.thread.record());
    assert_eq!(statistics.await, there.thread.statistics().await, "{when}");
    assert_eq!(record.await, there.thread.record().await, "{when}");
    now
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_shows_what_t3_holds_whatever_is_told_during_its_reads() {
    for seed in (0..20).chain([181, 188, 238]) {
        assert_shown(seed, false).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_shows_what_t3_holds_when_its_reads_end_before_the_news() {
    let seeds = (1_000..1_004).map(|seed| tokio::spawn(assert_shown(seed, true)));
    for seed in seeds.collect::<Vec<_>>() {
        seed.await.unwrap();
    }
}

fn write_in_the_oldest_turn(there: &mut There, some: usize) -> Vec<Value> {
    let mut events = Vec::new();
    while let Some(id) = there.writing().map(|item| item["id"].clone()) {
        events.push(there.end(&id, 0));
    }
    let oldest = there.runs.iter().position(|run| !is_hidden(run));
    if let Some(oldest) = oldest {
        events.extend(there.answer(oldest));
        events.extend(there.write(&format!("{some} ")));
    }
    events
}

async fn let_an_older_page_come_last(
    host: &Host,
    chance: &mut Chance,
    client: &mut Client,
    drops: &mut usize,
) {
    let connected = |drops| move || host.there.lock().unwrap().windows > drops;
    until("the last connection".to_owned(), connected(*drops)).await;
    let some = chance.below(1_000);
    host.change(|there| write_in_the_oldest_turn(there, some));
    host.send(usize::MAX);
    let message = {
        let mut there = host.there.lock().unwrap();
        let Some(id) = there.writing().map(|item| item["id"].clone()) else {
            return;
        };
        let rows = there.visible();
        let at = rows.iter().position(|row| row["item"]["id"] == id);
        if at >= rows.len().checked_sub(WINDOW) {
            return;
        }
        id
    };
    let ended = async {
        while client.is_waiting() {
            client.take_answers(host, false).await;
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    within("what the client asked before", ended).await;
    host.settled().await;
    let mut pages = host.hold_pages();
    *drops += 1;
    host.fake.drop_connection();
    until("the next connection".to_owned(), connected(*drops)).await;
    let recall = within("the recall", pages.recv()).await.unwrap();
    client.reach = Reach::Start;
    client.reload(host);
    let old = loop {
        let mut asked = within("the page of the message", pages.recv())
            .await
            .unwrap();
        host.read(&mut asked);
        let rows = asked.page.as_ref().unwrap()["items"].as_array().unwrap();
        if rows.iter().any(|row| row["item"]["id"] == message) {
            break asked;
        }
        host.answer(asked);
    };
    host.change(|there| there.write_last("the end"));
    host.there.lock().unwrap().asked = None;
    host.answer(recall);
    let recalled = async {
        while host.thread.send_once("new", "go on", true).await.is_err() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    within("the recall", recalled).await;
    host.send(usize::MAX);
    let sequence = host.there.lock().unwrap().sequence;
    until("the end".to_owned(), || host.thread.applied() == sequence).await;
    host.answer(old);
}

async fn let_a_read_end_before_the_news(host: &Host, chance: &mut Chance, client: &mut Client) {
    let some = chance.below(1_000);
    host.change(|there| write_in_the_oldest_turn(there, some));
    if some.is_multiple_of(3) {
        client.read_page(host);
    } else {
        client.reach = Reach::Start;
        client.reload(host);
    }
    let ended = async {
        while client.is_waiting() {
            client.take_answers(host, false).await;
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    within("a read without the news", ended).await;
    host.change(|there| act(there, 8, some));
}

fn revert_past_the_reach(host: &Host, client: &mut Client) {
    let named = match client.reach {
        Reach::Place(place) => place / TURN,
        _ => return,
    };
    loop {
        let undone = |there: &mut There| there.undo().into_iter().collect();
        let newest = {
            let there = host.there.lock().unwrap();
            there.runs.iter().rposition(|run| !is_hidden(run))
        };
        if newest.is_none_or(|run| (run as u64) + 1 < named) {
            break;
        }
        host.change(undone);
    }
    host.send(usize::MAX);
    client.reload(host);
}

async fn assert_shown(seed: u64, is_aimed: bool) {
    let mut chance = Chance(seed);
    let mut there = There::new();
    for _ in 0..1 + chance.below(6) {
        there.begin();
        let run = there.runs.len() - 1;
        for _ in 0..chance.below(5) {
            match chance.below(4) {
                0 => _ = there.command(run, "running"),
                1 => _ = there.answer(run),
                2 if chance.below(3) == 0 => _ = there.ask(run),
                _ => _ = there.command(run, "completed"),
            }
        }
    }
    let host = Host::attach(there).await;
    let mut pages = host.hold_pages();
    let mut waiting: Vec<Asked> = Vec::new();
    let mut drops = 0;
    let mut clients = [Client::default(), Client::default()];
    if is_aimed {
        clients[1].reach = Reach::Start;
    }
    for client in &mut clients {
        client.open(&host);
    }
    for round in 0..6 {
        let when = format!("seed {seed}, round {round}");
        for _ in 0..24 {
            waiting.extend(std::iter::from_fn(|| pages.try_recv().ok()));
            let some = chance.below(1_000);
            let client = &mut clients[some % 2];
            match chance.below(24) {
                0..=7 => host.change(|there| act(there, chance.below(12), some)),
                8..=10 => host.send(1 + some % 3),
                11 | 12 => client.read_page(&host),
                13 | 14 if !waiting.is_empty() => {
                    let at = some % waiting.len();
                    host.read(&mut waiting[at]);
                }
                15 | 16 if !waiting.is_empty() => {
                    host.answer(waiting.swap_remove(some % waiting.len()));
                }
                17 | 18 => client.catch_up(&host, some % 6),
                19 | 20 => client.take_answers(&host, false).await,
                21 if some.is_multiple_of(5) => client.drop_pages(&host),
                22 if some.is_multiple_of(5) => client.reload(&host),
                23 if some.is_multiple_of(7) && host.there.lock().unwrap().windows > drops => {
                    drops += 1;
                    host.fake.drop_connection();
                }
                _ => tokio::time::sleep(Duration::from_millis(1)).await,
            }
        }
        if is_aimed {
            host.there.lock().unwrap().asked = None;
            waiting.extend(std::iter::from_fn(|| pages.try_recv().ok()));
            for asked in waiting.drain(..) {
                host.answer(asked);
            }
            let client = &mut clients[0];
            match chance.below(4) {
                0 => revert_past_the_reach(&host, client),
                1 => let_an_older_page_come_last(&host, &mut chance, client, &mut drops).await,
                _ => let_a_read_end_before_the_news(&host, &mut chance, client).await,
            }
        }
        let mut settled = async || {
            loop {
                host.send(usize::MAX);
                waiting.extend(std::iter::from_fn(|| pages.try_recv().ok()));
                for asked in waiting.drain(..) {
                    host.answer(asked);
                }
                let is_settled = {
                    let there = host.there.lock().unwrap();
                    there.windows > drops && host.thread.applied() == there.sequence
                };
                for client in &mut clients {
                    client.catch_up(&host, usize::MAX);
                    client.take_answers(&host, false).await;
                }
                if is_settled && !clients.iter().any(Client::is_waiting) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        within(&when, settled()).await;
        host.there.lock().unwrap().asked = None;
        within(&when, settled()).await;
        let whole = assert_same(&host, &when).await;
        within(&when, settled()).await;
        for client in &clients {
            client.assert_true(&whole, &when);
        }
        assert_eq!(host.there.lock().unwrap().windows, drops + 1, "{when}");
        pages = host.hold_pages();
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
async fn a_host_that_is_gone_listens_no_more() {
    let t3 = Staged::start(long(1, 1)).await;
    let address = t3.fake.origin.replace("http://", "");
    tokio::net::TcpStream::connect(&address).await.unwrap();
    drop(t3);
    let refused = async {
        while tokio::net::TcpStream::connect(&address).await.is_ok() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    within("a refused connection", refused).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_holds_what_happened_while_it_was_read() {
    let host = Host::open(long(4, 3)).await;
    let cursor = host.thread.snapshot().earlier.unwrap();
    let mut pages = host.hold_pages();
    let news = async {
        let mut asked = within("the page", pages.recv()).await.unwrap();
        host.read(&mut asked);
        host.tell(|there| {
            let known = json!("turn-item:provider:i2003");
            vec![there.end(&known, 1), there.command(1, "completed")]
        })
        .await;
        host.answer(asked);
    };
    let (page, ()) = tokio::join!(host.thread.earlier(&cursor), news);
    let page = page.unwrap().0;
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
async fn what_is_written_while_an_older_message_is_read_belongs_to_it() {
    let mut there = long(1, 0);
    there.deltas = true;
    there.answer(0);
    there.write("one ");
    for _ in 0..WINDOW {
        there.command(0, "completed");
    }
    let t3 = Staged::start(there).await;
    let mut pages = t3.hold_pages();
    let thread = attach(&t3.fake).await;
    let host = Host { t3, thread };
    let mut asked = within("the page", pages.recv()).await.unwrap();
    host.read(&mut asked);
    host.change(|there| there.write("two "));
    host.send(1);
    let sequence = host.there.lock().unwrap().sequence;
    until("the text".to_owned(), || host.thread.applied() == sequence).await;
    host.there.lock().unwrap().asked = None;
    host.answer(asked);
    host.settled().await;
    let written = async || {
        let whole = host.complete().await.transcript;
        whole
            .iter()
            .map(|item| item.text.clone())
            .collect::<Vec<_>>()
    };
    assert!(written().await.contains(&"one two ".to_owned()));
    host.tell(|there| there.write("three ")).await;
    assert!(written().await.contains(&"one two three ".to_owned()));
    assert_eq!(host.there.lock().unwrap().windows, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_written_before_an_older_message_was_read_as_ended_is_passed_over() {
    let mut there = long(1, 0);
    there.deltas = true;
    there.answer(0);
    there.write("one ");
    there.begin();
    for _ in 0..WINDOW {
        there.command(1, "completed");
    }
    let t3 = Staged::start(there).await;
    let mut pages = t3.hold_pages();
    let thread = attach(&t3.fake).await;
    let host = Host { t3, thread };
    let asked = within("the page", pages.recv()).await.unwrap();
    host.change(|there| {
        let mut events = there.write("two ");
        let id = there.writing().unwrap()["id"].clone();
        events.push(there.end(&id, 0));
        events
    });
    host.there.lock().unwrap().asked = None;
    host.answer(asked);
    let older = host.thread.send_once("new", "go on", true);
    within("the older messages", older).await.unwrap();
    host.send(usize::MAX);
    host.settled().await;
    let whole = host.complete().await.transcript;
    assert!(whole.iter().any(|item| item.text == "one two "));
    assert_eq!(host.there.lock().unwrap().windows, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_page_after_the_recall_keeps_the_end_of_a_message() {
    let mut there = long(4, 3);
    there.deltas = true;
    let host = Host::open(there).await;
    let mut client = Client::default();
    let_an_older_page_come_last(&host, &mut Chance(1), &mut client, &mut 0).await;
    client.take_answers(&host, true).await;
    let written = client.views.iter().map(|view| &view.item);
    let written = written.filter(|item| item.text.ends_with("the end"));
    let ended: Vec<_> = written.map(|item| item.status).collect();
    assert_eq!(ended, [Some(crate::ItemStatus::Completed)]);
    assert_same(&host, "after the older page").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_window_without_a_cursor_never_passes_for_the_whole_thread() {
    let host = Host::open(long(4, 3)).await;
    let (_, mut events) = host.thread.subscribe_through(&Reach::Window).await.unwrap();
    let mut broken = host.there.lock().unwrap().window();
    broken["historyCursor"] = Value::Null;
    host.fake.push(SUBSCRIBE, vec![broken]);
    let ended = async { while events.recv().await.is_some() {} };
    within("the end of the events", ended).await;
    assert!(host.thread.snapshot().earlier.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_from_an_old_cursor_hides_nothing_between_it_and_the_window() {
    let mut there = long(2, 0);
    there.deltas = true;
    there.answer(1);
    there.write("one ");
    there.begin();
    for _ in 0..WINDOW {
        there.command(2, "completed");
    }
    let t3 = Staged::start(there).await;
    let mut pages = t3.hold_pages();
    let thread = attach(&t3.fake).await;
    let host = Host { t3, thread };
    let recall = within("the first page", pages.recv()).await.unwrap();
    let old = async {
        let asked = within("the old page", pages.recv()).await.unwrap();
        host.answer(asked);
    };
    let (page, ()) = tokio::join!(host.thread.earlier("2001"), old);
    page.unwrap();
    host.there.lock().unwrap().asked = None;
    host.answer(recall);
    host.settled().await;
    host.tell(|there| there.write("two ")).await;
    let whole = host.complete().await.transcript;
    assert!(whole.iter().any(|item| item.text == "one two "));
    assert_eq!(host.there.lock().unwrap().windows, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_item_only_a_page_brings_is_told_to_everyone_who_holds_its_turn() {
    let host = Host::open(long(4, 3)).await;
    let (snapshot, mut events) = host.thread.subscribe_through(&Reach::Window).await.unwrap();
    let cursor = snapshot.earlier.unwrap();
    let read = host.thread.earlier(&cursor).await.unwrap().0;
    host.change(|there| vec![there.command(1, "completed")]);
    let page = host.thread.earlier(&cursor).await.unwrap().0;
    let known = |item: &ItemId| read.items.iter().any(|read| read.id == *item);
    let new = page.items.iter().map(|item| item.id);
    let new: Vec<_> = new.filter(|item| !known(item)).collect();
    host.send(1);
    host.settled().await;
    let mut started = Vec::new();
    while let Some(told) = events.recv().now_or_never() {
        if let AgentEvent::ItemStarted { item, .. } = told.unwrap().event {
            started.push(item);
        }
    }
    assert_eq!((started.len(), started), (1, new));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_page_holds_what_a_newer_one_already_brought() {
    for is_told in [true, false] {
        let host = Host::open(long(4, 3)).await;
        let cursor = host.thread.snapshot().earlier.unwrap();
        let mut pages = host.hold_pages();
        let read = || {
            let (thread, cursor) = (host.thread.clone(), cursor.clone());
            tokio::spawn(async move { thread.earlier(&cursor).await.unwrap().0.items })
        };
        let old = read();
        let mut asked = within("the old page", pages.recv()).await.unwrap();
        host.read(&mut asked);
        host.change(|there| vec![there.command(1, "completed")]);
        let new = read();
        host.answer(within("the new page", pages.recv()).await.unwrap());
        let new = within("the new page", new).await.unwrap();
        if is_told {
            host.send(1);
            host.settled().await;
        }
        host.answer(asked);
        let old = within("the old page", old).await.unwrap();
        let late = |item: &&ChatItem| item.place == Some(2 * TURN + 5);
        let (told, brought) = (old.iter().find(late), new.iter().find(late));
        assert!(brought.is_some());
        assert_eq!(told, brought, "told: {is_told}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_read_from_the_item_a_client_names() {
    let host = Host::open(long(8, 3)).await;
    let whole = plain(&host.complete().await.transcript);
    let window = plain(&host.thread.snapshot().transcript);
    let mut lengths = Vec::new();
    let reaches = [Reach::Window]
        .into_iter()
        .chain((1..=8).rev().map(|turn| Reach::Place(turn * TURN + 1)))
        .chain([Reach::Item("source-1".to_owned()), Reach::Start]);
    for reach in reaches {
        let read = host.thread.snapshot_through(&reach).await.unwrap();
        let shown = plain(&read.transcript);
        assert!(whole.ends_with(&shown), "{reach:?}");
        assert_eq!(
            read.earlier.is_none(),
            shown.len() == whole.len(),
            "{reach:?}"
        );
        lengths.push(shown.len());
    }
    assert!(lengths[0] < whole.len() && lengths[0] >= window.len());
    assert!(lengths.is_sorted());
    assert_eq!(lengths.last(), Some(&whole.len()));
    assert!(lengths[8] < whole.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revert_of_what_a_client_names_does_not_read_the_whole_thread() {
    let host = Host::open(long(8, 3)).await;
    let cursor = host.thread.snapshot().earlier.unwrap();
    let read = host.thread.earlier(&cursor).await.unwrap().0;
    let named = read.items[0].turn.0;
    while host.thread.snapshot().turns.len() as u64 >= named {
        host.tell(|there| there.undo().into_iter().collect()).await;
    }
    let whole = plain(&host.complete().await.transcript);
    let reach = read.from.unwrap();
    let again = host.thread.snapshot_through(&reach).await.unwrap();
    assert!(again.earlier.is_some());
    assert!(again.transcript.len() < whole.len());
    assert!(whole.ends_with(&plain(&again.transcript)));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_message_a_page_brings_first_is_told_with_its_text() {
    let mut there = long(4, 3);
    there.deltas = true;
    let host = Host::open(there).await;
    let mut other = Client {
        reach: Reach::Start,
        ..Client::default()
    };
    other.open(&host);
    other.take_answers(&host, true).await;
    host.change(|there| there.answer(0));
    host.change(|there| there.write("one "));
    host.complete().await;
    host.change(|there| there.write("two "));
    host.send(usize::MAX);
    host.settled().await;
    other.catch_up(&host, usize::MAX);
    let whole = in_order(host.complete().await);
    let written = |item: &ChatItem| item.text == "one two ";
    assert!(whole.transcript.iter().any(written));
    other.assert_true(&whole, "told");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_prompt_from_a_page_never_replaces_a_newer_one() {
    for recall_is_first in [true, false] {
        assert_newer_prompt_stays(recall_is_first).await;
    }
}

async fn assert_newer_prompt_stays(recall_is_first: bool) {
    let t3 = Staged::start(long(4, 3)).await;
    let mut pages = t3.hold_pages();
    let thread = attach(&t3.fake).await;
    let host = Host { t3, thread };
    let mut recall = within("the first page", pages.recv()).await.unwrap();
    while !recall.path.contains("cursor=1") {
        host.answer(recall);
        recall = within("the next page", pages.recv()).await.unwrap();
    }
    host.read(&mut recall);
    let reading = tokio::spawn({
        let thread = host.thread.clone();
        async move { thread.snapshot_through(&Reach::Start).await }
    });
    let mut asked = within("a page of the reader", pages.recv()).await.unwrap();
    while !asked.path.contains("cursor=1") {
        host.answer(asked);
        asked = within("a page of the reader", pages.recv()).await.unwrap();
    }
    host.read(&mut asked);
    let mut next = [recall, asked];
    if !recall_is_first {
        next.reverse();
    }
    host.change(|there| {
        let mut prompt = there.own().next().unwrap().clone();
        prompt["text"] = json!("asked anew");
        vec![there.put(prompt)]
    });
    host.send(usize::MAX);
    let sequence = host.there.lock().unwrap().sequence;
    until("the prompt".to_owned(), || {
        host.thread.applied() == sequence
    })
    .await;
    host.there.lock().unwrap().asked = None;
    let first = || host.thread.snapshot().turns[0].prompt.clone();
    for asked in next {
        host.answer(asked);
        until("a prompt".to_owned(), || !first().is_empty()).await;
        assert_eq!(first(), "asked anew");
    }
    let whole = reading.await.unwrap().unwrap();
    assert_eq!(whole.turns[0].prompt, "asked anew");
    assert_eq!(first(), "asked anew");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_broken_page_ends_a_read_and_never_the_thread() {
    let mut there = long(2, 0);
    there.deltas = true;
    there.answer(0);
    there.write("one ");
    there.begin();
    for _ in 0..WINDOW {
        there.command(2, "completed");
    }
    let t3 = Staged::start(there).await;
    let mut pages = t3.hold_pages();
    let thread = attach(&t3.fake).await;
    let host = Host { t3, thread };
    let recall = within("the first page", pages.recv()).await.unwrap();
    host.change(|there| there.write("two "));
    host.send(usize::MAX);
    let broken = |cursor: Option<&str>| {
        json!({"snapshotSequence": host.there.lock().unwrap().sequence, "items": [],
            "hasMoreHistory": true, "nextCursor": cursor})
    };
    let reads = |reach: Reach| {
        let thread = host.thread.clone();
        tokio::spawn(async move { thread.snapshot_through(&reach).await })
    };
    let read = reads(Reach::Start);
    let asked = within("a page", pages.recv()).await.unwrap();
    asked.answer.send(broken(None)).unwrap();
    let error = read.await.unwrap().unwrap_err();
    assert!(error.contains("cursor"), "{error}");
    let read = reads(Reach::Start);
    let circle = async {
        for next in ["1500", "1400", "1300"].iter().cycle() {
            let asked = pages.recv().await.unwrap();
            if asked.answer.send(broken(Some(next))).is_err() || read.is_finished() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
            if read.is_finished() {
                return;
            }
        }
    };
    within("the end of a circle", circle).await;
    let error = read.await.unwrap().unwrap_err();
    assert!(error.contains("same page"), "{error}");
    host.there.lock().unwrap().asked = None;
    let _ = recall.answer.send(broken(None));
    host.settled().await;
    let written = |item: &ChatItem| item.text == "one two ";
    let whole = host.complete().await.transcript;
    assert!(whole.iter().any(written));
    assert_eq!(host.there.lock().unwrap().windows, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_setup_is_hidden_only_by_a_message_sent_after_the_first() {
    for (turns, untold, hidden) in [(1, 0, false), (1, 1, false), (2, 0, true)] {
        let mut there = long(turns, 2 * WINDOW);
        if untold > 0 {
            there.runs.push(run("r2", 2, "starting", "m2"));
        }
        there.setup = Some(json!({"threadId": "thread-1", "phase": "failed",
            "startedAt": at(0), "endedAt": null, "stages": [], "sequence": 1, "attemptId": "one"}));
        let host = Host::attach(there).await;
        host.fake.received(SETUP, 1).await;
        let is_hidden = || host.thread.snapshot().activity.setup.is_none();
        let when = format!("the setup of {turns} and {untold}");
        until(when, || is_hidden() == hidden).await;
        let recalled = host.thread.send_once("new", "go on", true);
        within("the older messages", recalled).await.unwrap();
        assert_eq!(is_hidden(), hidden);
    }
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
    let (unsent, mut whole) = mpsc::unbounded_channel();
    host.there.lock().unwrap().held_whole = Some(unsent);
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
async fn statistics_hold_what_was_told_before_they_were_asked_for() {
    let host = Host::open(long(4, 3)).await;
    let calls = async || host.thread.statistics().await.unwrap().tools[0].succeeded;
    let more = |there: &mut There| vec![there.command(0, "completed")];
    let old = host.there.lock().unwrap().whole();
    host.tell(more).await;
    let (unsent, mut wholes) = mpsc::unbounded_channel();
    host.there.lock().unwrap().held_whole = Some(unsent);
    let outdated = async {
        wholes.recv().await.unwrap();
        let id = host.fake.request_id(SUBSCRIBE);
        host.fake.answer(chunk(&id, vec![old]));
    };
    assert_eq!(tokio::join!(outdated, calls()).1, 13);

    host.tell(more).await;
    let (unsent, mut wholes) = mpsc::unbounded_channel();
    host.there.lock().unwrap().held_whole = Some(unsent);
    let later = async {
        let first = wholes.recv().await.unwrap();
        host.tell(more).await;
        assert_eq!(calls().await, 15);
        host.fake.answer(first);
    };
    let ((), first) = tokio::join!(later, calls());
    assert!([14, 15].contains(&first));
    let read = host.there.lock().unwrap().wholes;
    assert_eq!(calls().await, 15);
    assert_eq!(host.there.lock().unwrap().wholes, read);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_told_above_the_window_is_not_sent_again() {
    let mut there = long(4, 1);
    let mut steer = there.fresh(0, "user_message", "completed");
    steer["messageId"] = json!("steer");
    steer["text"] = json!("go on");
    there.put(steer);
    let (asked, mut pages) = mpsc::unbounded_channel();
    there.asked = Some(asked);
    let host = Host::attach(there).await;
    let asked = within("the page", pages.recv()).await.unwrap();
    host.there.lock().unwrap().asked = None;
    let sent = || {
        let dispatched = host.fake.payloads("orchestration.dispatchCommand");
        let ids = dispatched.iter().map(|sent| sent["messageId"].clone());
        ids.collect::<Vec<_>>()
    };
    host.thread.send_once("steer", "go on", true).await.unwrap();
    assert_eq!(sent(), Vec::<Value>::new());
    host.thread.send_once("new", "go on", true).await.unwrap();
    assert_eq!(sent(), ["new"]);
    host.answer(asked);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_set_is_told_once_after_the_turn_that_lost_it() {
    let host = Host::open(long(6, 3)).await;
    let notice = |item: &ChatItem| item.id == set_missing(0).id;
    for lost in 0..=6 {
        let snapshot = host.thread.snapshot();
        let (mut items, mut cursor) = (snapshot.transcript, snapshot.earlier);
        tell_missing(&mut items, false, u64::MAX, lost);
        while let Some(from) = cursor {
            let (mut page, later) = host.thread.earlier(&from).await.unwrap();
            tell_missing(&mut page.items, page.cursor.is_none(), later, lost);
            items.splice(..0, page.items);
            cursor = page.cursor;
        }
        let told: Vec<_> = (0..items.len()).filter(|at| notice(&items[*at])).collect();
        let own = |item: &&ChatItem| item.turn.0 <= lost && !notice(item);
        assert_eq!(
            told,
            [items.iter().filter(own).count()],
            "lost in turn {lost}"
        );
    }
    let mut nothing = Vec::new();
    tell_missing(&mut nothing, false, u64::MAX, 4);
    assert!(nothing.is_empty());
    tell_missing(&mut nothing, true, u64::MAX, 4);
    assert_eq!(nothing.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_goes_to_the_provider_thread_that_asked_last_whatever_is_read_after_it() {
    let mut there = long(5, 3);
    for (run, provider) in [(0, "first"), (2, "last")] {
        let mut asked = there.fresh(run, "system_notice", "completed");
        asked["mcpSignIn"] = json!({"server": "Linear"});
        asked["providerThreadId"] = json!(provider);
        there.put(asked);
    }
    let host = Host::open(there).await;
    for _ in 0..2 {
        let mut cursor = host.thread.snapshot().earlier;
        while let Some(from) = cursor {
            cursor = host.thread.earlier(&from).await.unwrap().0.cursor;
        }
        host.thread.start_mcp_sign_in("Linear").await.unwrap_err();
    }
    let asked = host.fake.payloads("provider.mcpSignIn.start");
    let threads: Vec<_> = asked
        .iter()
        .map(|asked| &asked["providerThreadId"])
        .collect();
    assert_eq!(threads, ["last", "last"]);
}
