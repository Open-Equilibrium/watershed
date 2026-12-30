use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use meta_harness_core::remote::{Thread, connection_lost, may_pass};
use meta_harness_core::{AgentEvent, Reach, StreamPoint, ThreadEvent, Watch};
use tokio::sync::{Notify, mpsc, watch};

use crate::api::events::{BridgeEvent, BridgeEventKind};
use crate::api::session::RUNTIME;
use crate::api::thread::BridgeSnapshot;
use crate::frb_generated::{SseEncode, StreamSink};
use crate::state::locked;

pub(crate) fn push(batch: &mut Vec<BridgeEvent>, event: BridgeEvent, credit: &Credit) {
    if let Some(last) = batch.last_mut()
        && last.kind == event.kind
        && event.kind == BridgeEventKind::ContentDelta
        && last.item.as_ref().map(|item| item.id) == event.item.as_ref().map(|item| item.id)
        && credit.may_merge(last.sequence, event.sequence)
        && let (Some(text), Some(more)) = (last.text.as_mut(), event.text.as_deref())
    {
        text.push_str(more);
        last.sequence = event.sequence;
        return;
    }
    batch.push(event);
}

const STREAM_WINDOW: std::time::Duration = std::time::Duration::from_millis(50);

pub(crate) const WINDOW: usize = 256;

const WINDOW_BYTES: usize = 8 * 1024 * 1024;

pub(crate) const PENDING_LIMIT: usize = 256;

pub(crate) const MOST_ANSWERED: usize = 64;

pub(crate) struct Credit {
    applied: AtomicU64,
    pub(crate) reads: Mutex<Reads>,
    closed: watch::Sender<bool>,
    notify: Notify,
}

#[derive(Default)]
pub(crate) struct Reads {
    running: u64,
    pub(crate) answered: Vec<(i64, i64)>,
}

impl Default for Credit {
    fn default() -> Self {
        Self {
            applied: AtomicU64::default(),
            reads: Mutex::default(),
            closed: watch::channel(false).0,
            notify: Notify::default(),
        }
    }
}

impl Credit {
    pub(crate) fn confirm(&self, applied: u64) {
        self.applied.fetch_max(applied, Ordering::AcqRel);
        self.notify.notify_one();
    }

    pub(crate) fn close(&self) {
        self.closed.send_replace(true);
    }

    pub(crate) fn applied(&self) -> u64 {
        self.applied.load(Ordering::Acquire)
    }

    pub(crate) fn read<T>(
        &self,
        read: impl FnOnce() -> Result<T, String>,
        sequence: impl Fn(&T) -> i64,
    ) -> Result<T, String> {
        locked(&self.reads).running += 1;
        let answer = read();
        let reads = &mut *locked(&self.reads);
        reads.running -= 1;
        if let Some(sequence) = answer.as_ref().ok().map(sequence) {
            reads.answered.push((sequence, sequence));
        }
        if reads.answered.len() > MOST_ANSWERED {
            let (first, last) = reads.answered.remove(0);
            let next = &mut reads.answered[0];
            *next = (next.0.min(first), next.1.max(last));
        }
        answer
    }

    fn may_merge(&self, last: i64, next: i64) -> bool {
        let reads = &mut *locked(&self.reads);
        reads.answered.retain(|(_, latest)| *latest >= last);
        reads.running == 0 && reads.answered.iter().all(|(first, _)| *first >= next)
    }

    fn is_closed(&self) -> bool {
        *self.closed.borrow()
    }

    async fn wait_closed(&self) {
        let _ = self.closed.subscribe().wait_for(|closed| *closed).await;
    }

    async fn wait(&self) {
        tokio::select! {
            () = self.notify.notified() => {}
            () = self.wait_closed() => {}
        }
    }
}

type Replay = std::vec::IntoIter<ThreadEvent>;

#[derive(Default)]
pub(crate) struct Outbox {
    pub(crate) pending: Vec<BridgeEvent>,
    sent: u64,
    behind: bool,
}

impl Outbox {
    pub(crate) fn admit(&mut self, event: BridgeEvent, credit: &Credit) {
        if self.unconfirmed(credit) >= WINDOW as u64 {
            self.pending.push(event);
        } else {
            push(&mut self.pending, event, credit);
        }
        if self.pending.len() > PENDING_LIMIT {
            let waiting = self.pending.len();
            self.pending.retain(|event| !is_partial(event));
            if self.pending.len() < waiting && !self.behind {
                self.fell_behind();
            }
        }
    }

    pub(crate) fn fell_behind(&mut self) {
        let sequence = self.pending.last().map_or(0, |event| event.sequence);
        self.pending
            .push(crate::convert::event(BridgeEventKind::FellBehind, sequence));
        self.behind = true;
    }

    fn start_over(&mut self, snapshot: BridgeSnapshot) {
        self.pending.clear();
        self.pending.push(BridgeEvent {
            snapshot: Some(snapshot),
            ..crate::convert::event(BridgeEventKind::FellBehind, 0)
        });
        self.behind = false;
    }

    fn catch_up(&mut self, missed: &mut Replay, credit: &Credit) -> bool {
        while self.pending.len() < PENDING_LIMIT {
            let Some(event) = missed.next() else {
                self.pending
                    .push(crate::convert::event(BridgeEventKind::AgentChanged, 0));
                return true;
            };
            self.admit(BridgeEvent::from(event), credit);
        }
        false
    }

    pub(crate) fn open(&self) -> bool {
        self.pending.len() <= PENDING_LIMIT
    }

    fn unconfirmed(&self, credit: &Credit) -> u64 {
        self.sent.saturating_sub(credit.applied())
    }

    fn send(&mut self, credit: &Credit, deliver: &mut impl FnMut(BridgeEvent) -> bool) -> bool {
        let room = (WINDOW as u64).saturating_sub(self.unconfirmed(credit));
        let count = room.min(self.pending.len() as u64) as usize;
        for event in self.pending.drain(..count) {
            if event.kind == BridgeEventKind::FellBehind {
                self.behind = false;
            }
            self.sent += 1;
            if !deliver(event) {
                return false;
            }
        }
        true
    }
}

fn is_partial(event: &BridgeEvent) -> bool {
    event.kind == BridgeEventKind::ContentDelta
}

async fn next_or_wake(
    credit: &Credit,
    receiver: &mut mpsc::Receiver<ThreadEvent>,
) -> Option<Option<ThreadEvent>> {
    let mut woken = Box::pin(credit.wait());
    std::future::poll_fn(|context| {
        if woken.as_mut().poll(context).is_ready() {
            return std::task::Poll::Ready(None);
        }
        receiver.poll_recv(context).map(Some)
    })
    .await
}

pub(crate) struct Generation(Mutex<watch::Sender<u64>>);

impl Default for Generation {
    fn default() -> Self {
        Self(Mutex::new(watch::channel(0).0))
    }
}

impl Generation {
    pub(crate) fn replace(&self) -> watch::Receiver<u64> {
        let sender = self.lock();
        sender.send_modify(|generation| *generation += 1);
        sender.subscribe()
    }

    pub(crate) fn stop(&self) {
        self.lock().send_modify(|generation| *generation += 1);
    }

    fn lock(&self) -> MutexGuard<'_, watch::Sender<u64>> {
        locked(&self.0)
    }
}

pub(crate) struct Readings(watch::Sender<i64>);

impl Default for Readings {
    fn default() -> Self {
        Self(watch::channel(0).0)
    }
}

impl Readings {
    pub(crate) fn start(&self, reading: i64, following: impl Future<Output = ()> + Send + 'static) {
        let mut stopped = self.0.subscribe();
        RUNTIME.spawn(async move {
            tokio::select! {
                biased;
                _ = stopped.wait_for(|stopped| *stopped >= reading) => {}
                () = following => {}
            }
        });
    }

    pub(crate) fn stop(&self, reading: i64) {
        self.0
            .send_modify(|stopped| *stopped = reading.max(*stopped));
    }
}

#[derive(Default)]
pub(crate) struct View {
    pub(crate) generation: Generation,
    pub(crate) credit: Arc<Credit>,
}

pub(crate) async fn until_ended<S, T>(
    ended: &mut watch::Receiver<S>,
    next: impl Future<Output = T>,
) -> Option<T> {
    tokio::select! {
        biased;
        _ = ended.changed() => None,
        value = next => Some(value),
    }
}

pub(crate) async fn next_item<S, T>(
    ended: &mut watch::Receiver<S>,
    next: impl Future<Output = Result<Option<T>, String>>,
) -> Option<Result<T, String>> {
    match until_ended(ended, next).await? {
        Ok(item) => item.map(Ok),
        Err(error) => Some(Err(error)),
    }
}

const RETRY_FIRST: std::time::Duration = std::time::Duration::from_millis(500);
const RETRY_MAX: std::time::Duration = std::time::Duration::from_secs(5);

pub(crate) async fn reconnect<S, T, Fut: Future<Output = Result<T, String>>>(
    ended: &mut watch::Receiver<S>,
    attempt: impl FnMut() -> Fut,
) -> Option<Result<T, String>> {
    until_ended(ended, connected(attempt)).await
}

pub(crate) async fn connected<T, Fut: Future<Output = Result<T, String>>>(
    mut attempt: impl FnMut() -> Fut,
) -> Result<T, String> {
    let mut pause = RETRY_FIRST;
    loop {
        match attempt().await {
            Err(error) if connection_lost(&error) => {}
            answer => return answer,
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(RETRY_MAX);
    }
}

pub(crate) async fn follow_list<T, Fut>(
    mut opened: Result<Watch<T>, String>,
    mut open: impl FnMut() -> Fut,
    mut deliver: impl FnMut(Result<T, String>) -> bool,
) where
    T: Clone + Send + Sync + 'static,
    Fut: Future<Output = Result<Watch<T>, String>>,
{
    loop {
        let mut watch = match opened {
            Ok(watch) => watch,
            Err(error) => {
                deliver(Err(error));
                return;
            }
        };
        let mut shown = Some(watch.current());
        while let Some(value) = shown {
            if !deliver(Ok(value)) {
                return;
            }
            shown = watch.changed().await;
        }
        opened = connected(&mut open).await;
    }
}

pub(crate) trait Items<T> {
    fn next(&mut self) -> impl Future<Output = Result<Option<T>, String>> + Send;
}

pub(crate) struct Unread {
    credit: Arc<Credit>,
    confirmed: u64,
    sizes: VecDeque<usize>,
}

impl Unread {
    pub(crate) fn of(credit: Arc<Credit>) -> Arc<tokio::sync::Mutex<Self>> {
        Arc::new(tokio::sync::Mutex::new(Self {
            credit,
            confirmed: 0,
            sizes: VecDeque::new(),
        }))
    }

    async fn room(&mut self) {
        loop {
            let applied = self.credit.applied();
            while self.confirmed < applied && self.sizes.pop_front().is_some() {
                self.confirmed += 1;
            }
            if self.sizes.len() < WINDOW && self.sizes.iter().sum::<usize>() < WINDOW_BYTES {
                return;
            }
            self.credit.wait().await;
        }
    }
}

pub(crate) struct Acknowledged<T, I> {
    pub(crate) items: I,
    pub(crate) size: fn(&T) -> usize,
    pub(crate) unread: Arc<tokio::sync::Mutex<Unread>>,
}

impl<T: Send, I: Items<T> + Send> Items<T> for Acknowledged<T, I> {
    async fn next(&mut self) -> Result<Option<T>, String> {
        let mut unread = self.unread.lock().await;
        unread.room().await;
        let item = self.items.next().await?;
        unread.sizes.extend(item.as_ref().map(self.size));
        Ok(item)
    }
}

pub(crate) async fn follow_items<S, T, I: Items<T>, Fut: Future<Output = Result<I, String>>>(
    ended: &mut watch::Receiver<S>,
    mut open: impl FnMut() -> Fut,
    mut deliver: impl FnMut(Result<T, String>) -> bool,
) {
    let mut pause = RETRY_FIRST;
    loop {
        let error = match until_ended(ended, open()).await {
            None => return,
            Some(Err(error)) => error,
            Some(Ok(mut items)) => loop {
                match next_item(ended, items.next()).await {
                    None => return,
                    Some(Err(error)) => break error,
                    Some(item) => {
                        pause = RETRY_FIRST;
                        if !deliver(item) {
                            return;
                        }
                    }
                }
            },
        };
        let passes = may_pass(&error);
        if !deliver(Err(error)) || !passes {
            return;
        }
        if until_ended(ended, tokio::time::sleep(pause))
            .await
            .is_none()
        {
            return;
        }
        pause = (pause * 2).min(RETRY_MAX);
    }
}

#[derive(Default)]
pub(crate) struct Subscribed<T> {
    held: Mutex<Option<Watch<T>>>,
    generation: Generation,
}

impl<T: Clone + Send + Sync + 'static> Subscribed<T> {
    pub(crate) fn hold(&self, watch: Watch<T>) -> T {
        let current = watch.current();
        *locked(&self.held) = Some(watch);
        current
    }

    pub(crate) fn follow<Fut: Future<Output = Result<Watch<T>, String>> + Send + 'static>(
        &self,
        name: &str,
        thread: &Thread,
        open: fn(Thread) -> Fut,
        deliver: impl FnMut(T) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let watch = locked(&self.held)
            .take()
            .ok_or_else(|| format!("Subscribe to the {name} before streaming them."))?;
        let thread = thread.clone();
        let mut ended = self.generation.replace();
        RUNTIME.spawn(async move {
            follow_watch(watch, &mut ended, || open(thread.clone()), deliver).await;
        });
        Ok(())
    }

    pub(crate) fn stop(&self) {
        self.generation.stop();
    }

    pub(crate) fn forget(&self) {
        self.stop();
        locked(&self.held).take();
    }
}

pub(crate) async fn follow_watch<S, T: Clone, Fut: Future<Output = Result<Watch<T>, String>>>(
    mut watch: Watch<T>,
    ended: &mut watch::Receiver<S>,
    mut open: impl FnMut() -> Fut,
    mut deliver: impl FnMut(T) -> bool,
) {
    loop {
        match until_ended(ended, watch.changed()).await {
            None => return,
            Some(Some(value)) => {
                if !deliver(value) {
                    return;
                }
            }
            Some(None) => {
                let Some(Ok(reopened)) = reconnect(ended, &mut open).await else {
                    return;
                };
                watch = reopened;
                if !deliver(watch.current()) {
                    return;
                }
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Loaded {
    pub(crate) reach: Reach,
    pub(crate) drops: u64,
}

impl Loaded {
    pub(crate) fn drop_earlier(&mut self) {
        self.reach = Reach::Window;
        self.drops += 1;
    }
}

pub(crate) async fn through<T, Read: Future<Output = Result<T, String>>>(
    loaded: &Mutex<Loaded>,
    read: impl Fn(Reach) -> Read,
) -> Result<T, String> {
    let reach = locked(loaded).reach.clone();
    let is_window = reach == Reach::Window;
    match read(reach).await {
        Err(error) if !is_window && !connection_lost(&error) => {
            locked(loaded).drop_earlier();
            read(Reach::Window).await
        }
        answer => answer,
    }
}

pub(crate) struct Opened {
    pub(crate) point: Option<StreamPoint>,
    pub(crate) events: mpsc::Receiver<ThreadEvent>,
}

impl Opened {
    fn took(&mut self, event: &ThreadEvent) {
        if let Some(point) = &mut self.point {
            point.count += u64::from(event.event != AgentEvent::AgentChanged);
        }
    }
}

pub(crate) enum Missed {
    Events(Vec<ThreadEvent>),
    Everything(Box<BridgeSnapshot>),
}

pub(crate) async fn forward<Next: Future<Output = Option<(Missed, Opened)>>>(
    mut opened: Opened,
    mut resubscribe: impl FnMut(Option<StreamPoint>) -> Next,
    credit: Arc<Credit>,
    mut deliver: impl FnMut(BridgeEvent) -> bool,
) {
    let mut outbox = Outbox::default();
    let mut replay: Option<Replay> = None;
    loop {
        if credit.is_closed() {
            return;
        }
        if !outbox.send(&credit, &mut deliver) {
            return;
        }
        if let Some(missed) = &mut replay
            && outbox.pending.len() < PENDING_LIMIT
        {
            if outbox.catch_up(missed, &credit) {
                replay = None;
            }
            continue;
        }
        if replay.is_some() || !outbox.open() {
            credit.wait().await;
            continue;
        }
        let idle = outbox.pending.is_empty();
        match next_or_wake(&credit, &mut opened.events).await {
            Some(Some(event)) => {
                opened.took(&event);
                outbox.admit(BridgeEvent::from(event), &credit);
                if idle {
                    gather(
                        &mut outbox,
                        &mut opened,
                        &credit,
                        tokio::time::sleep(STREAM_WINDOW),
                    )
                    .await;
                }
            }
            Some(None) => {
                let mut attempt = Box::pin(resubscribe(opened.point.clone()));
                let next = loop {
                    tokio::select! {
                        next = &mut attempt => break next,
                        () = credit.wait() => {
                            if credit.is_closed() || !outbox.send(&credit, &mut deliver) {
                                return;
                            }
                        }
                    }
                };
                let Some((missed, next)) = next else {
                    return send_waiting(&mut outbox, &credit, &mut deliver).await;
                };
                opened = next;
                match missed {
                    Missed::Events(events) => replay = Some(events.into_iter()),
                    Missed::Everything(snapshot) => outbox.start_over(*snapshot),
                }
            }
            None => {}
        }
    }
}

async fn send_waiting(
    outbox: &mut Outbox,
    credit: &Credit,
    deliver: &mut impl FnMut(BridgeEvent) -> bool,
) {
    while !credit.is_closed() && outbox.send(credit, deliver) && !outbox.pending.is_empty() {
        credit.wait().await;
    }
}

pub(crate) async fn gather(
    outbox: &mut Outbox,
    opened: &mut Opened,
    credit: &Credit,
    window: impl Future<Output = ()>,
) {
    let mut window = Box::pin(window);
    while outbox.open() && outbox.pending.last().is_some_and(is_partial) {
        let next = std::future::poll_fn(|context| {
            if window.as_mut().poll(context).is_ready() {
                return std::task::Poll::Ready(None);
            }
            opened.events.poll_recv(context).map(Some)
        })
        .await;
        match next {
            Some(Some(event)) => {
                opened.took(&event);
                outbox.admit(BridgeEvent::from(event), credit);
            }
            _ => break,
        }
    }
}

pub(crate) trait Sink<T>: Clone + Send + 'static {
    fn send(&self, item: T) -> bool;
    fn fail(&self, error: String) -> bool;
}

impl<T: SseEncode + Clone + Send + 'static> Sink<T> for StreamSink<T> {
    fn send(&self, item: T) -> bool {
        self.add(item).is_ok()
    }

    fn fail(&self, error: String) -> bool {
        self.add_error(error).is_ok()
    }
}

pub(crate) fn attach<T: Send + 'static, S: Sink<T>>(
    sink: S,
    start: impl FnOnce(Box<dyn FnMut(T) -> bool + Send>) -> Result<(), String>,
) -> Result<(), String> {
    attach_results(sink, |mut deliver| {
        start(Box::new(move |item| deliver(Ok(item))))
    })
}

pub(crate) fn attach_results<T: Send + 'static, S: Sink<T>>(
    sink: S,
    start: impl FnOnce(Box<dyn FnMut(Result<T, String>) -> bool + Send>) -> Result<(), String>,
) -> Result<(), String> {
    let feed = sink.clone();
    if let Err(error) = start(Box::new(move |item| match item {
        Ok(item) => feed.send(item),
        Err(error) => feed.fail(error),
    })) {
        let _ = sink.fail(error);
    }
    Ok(())
}
