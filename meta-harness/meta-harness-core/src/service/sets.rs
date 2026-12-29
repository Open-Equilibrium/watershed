use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{Notify, OwnedMutexGuard, oneshot};
use tokio::time::Instant;

use super::{Shared, agents, carry, carry::LAST_RETRY, to, tools};
use crate::device_threads::{Pairing, Starting};
use crate::host::{HostThread, scheduled_tasks, workflows};
use crate::instruction_sources::{self, Found};
use crate::requests::Begins;
use crate::store::Store;
use crate::t3::{Client, Using};
use crate::thread_sets::{self, Binding, Offered};
use crate::unfinished_moves::{self, State};
use crate::util::{TIMEOUT, lock};
use crate::{
    CarriedTools, Ceilings, ChatItem, ItemDetail, ItemId, ItemKind, Project, SetChoice, Snapshot,
    StartThread, Thread, ThreadTools, ToolChanges, TurnId,
};

const OWED: &str = "This thread may still reach tools it no longer has. That ends only once its \
                    work has ended, no message is queued and no question is open. Wait or stop it, \
                    delete its queued messages, dismiss its question, then try again.";
const ANSWERS: &str = "The turn that asked this question has ended, so an answer starts a new one. \
                       Dismiss the question or stop the thread, then send your answer as a \
                       message.";
const OTHERS: &str = "Something else changes the thread's tools in T3.";
const SLOW_MAKER: &str = "T3 did not answer in time.";
const SLOW: &str = "T3 did not take the thread's tools in time.";
const MOVED: &str = "The tools of this agent host changed just now. Try again.";

pub(crate) struct ThreadSets {
    threads: std::sync::Mutex<Threads>,
    own: std::sync::Mutex<BTreeMap<String, Arc<tokio::sync::Mutex<()>>>>,
    changes: AtomicU64,
    wake: Notify,
    answer: Duration,
    retry: Duration,
}

impl Default for ThreadSets {
    fn default() -> Self {
        Self::waiting(TIMEOUT, agents::RETRY)
    }
}

impl ThreadSets {
    pub(crate) fn waiting(answer: Duration, retry: Duration) -> Self {
        Self {
            threads: Default::default(),
            own: Default::default(),
            changes: AtomicU64::new(1),
            wake: Notify::default(),
            answer,
            retry,
        }
    }

    pub(crate) fn wake(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
        self.wake.notify_one();
    }

    async fn alone_with(&self, thread: &str) -> OwnedMutexGuard<()> {
        let own = {
            let mut own = lock(&self.own);
            own.retain(|_, held| Arc::strong_count(held) > 1);
            own.entry(thread.to_owned()).or_default().clone()
        };
        own.lock_owned().await
    }

    fn renew(&self, threads: &mut Threads, store: &Store) -> Result<(), String> {
        let read = self.changes.load(Ordering::SeqCst);
        threads.renew(store)?;
        threads.read = read;
        Ok(())
    }

    async fn push(
        &self,
        client: &Client,
        store: &Store,
        thread: &str,
        tools: ToolChanges,
    ) -> Result<(), String> {
        let only = {
            let mut threads = lock(&self.threads);
            let (offered, bound) = store.offered_to(thread)?;
            let still = match &bound {
                Some(bound) => offered.tools(bound) == tools,
                None => !threads.bound.contains_key(thread),
            };
            if !still {
                self.changes.fetch_add(1, Ordering::SeqCst);
                return Ok(());
            }
            threads.tells(thread, &tools)
        };
        let pushed = thread_sets::push(client, thread, &tools);
        self.told(client, thread, &tools, only, pushed).await
    }

    async fn told(
        &self,
        client: &Client,
        thread: &str,
        tools: &ToolChanges,
        only: bool,
        pushed: impl Future<Output = Result<u64, String>>,
    ) -> Result<(), String> {
        let answer = tokio::time::timeout(self.answer, pushed).await;
        let refusal = match answer.map_err(|_| SLOW)? {
            Ok(sequence) => {
                lock(&self.threads).took(thread, tools, sequence);
                return Ok(());
            }
            Err(error) => error,
        };
        if !crate::remote::may_pass(&refusal) && (only || self.list(client).await.is_ok()) {
            lock(&self.threads).unanswered.remove(thread);
        }
        Err(refusal)
    }

    pub(crate) async fn switch(
        &self,
        store: &Store,
        thread: &Thread,
        choice: &SetChoice,
        changes: ToolChanges,
        turned: &BTreeMap<String, bool>,
    ) -> Result<(), String> {
        let _own = self.alone_with(thread.id()).await;
        let (offered, earlier) = store.offered_after(thread.id())?;
        let binding = offered.switched(earlier.as_ref(), choice, changes, turned);
        let tools = offered.tools(&binding.clone().unwrap_or_default());
        let only = lock(&self.threads).tells(thread.id(), &tools);
        let pushed = thread.set_tools(&tools);
        let told = self.told(&thread.client, thread.id(), &tools, only, pushed);
        let told = told.await;
        let stored = told.and_then(|()| {
            store.rebind(thread.id(), |now, bound| {
                if bound == earlier.as_ref() && now.servers == offered.servers {
                    Ok(binding)
                } else {
                    Err(MOVED.to_owned())
                }
            })
        });
        self.wake();
        stored.map(|_| ())
    }

    pub(crate) fn shown(
        &self,
        store: &Store,
        thread: &Thread,
    ) -> Result<Option<ThreadTools>, String> {
        let threads = lock(&self.threads);
        let (offered, bound) = store.offered_to(thread.id())?;
        let heard = thread.applied();
        let row = threads.rows.get(thread.id());
        let tools = match row.filter(|row| row.sequence > heard) {
            Some(row) => row.tools.clone(),
            None => thread.tools(),
        };
        let mut shown = offered.shown(bound.as_ref(), &tools);
        if let Some(shown) = &mut shown {
            shown.pending |= threads.unanswered.contains_key(thread.id());
            let wanted = threads.wanted(thread.id());
            shown.reaches_lost = wanted.is_some_and(|wanted| wanted.loses);
        }
        Ok(shown)
    }

    pub(crate) fn mark(&self, listed: &mut [HostThread]) {
        let threads = lock(&self.threads);
        for HostThread { thread, .. } in listed {
            thread.reaches_lost = threads.reaches_lost(&thread.id);
        }
    }

    pub(crate) async fn unlaunched(
        &self,
        store: &Store,
        project: &Project,
        thread: &str,
        tried: Option<&Binding>,
        earlier: Option<Binding>,
    ) -> Result<(), String> {
        match (project.is_listed(thread).await, earlier) {
            (Ok(false), _) => {
                instruction_sources::forget(&store.db(), thread)?;
                thread_sets::forget(&store.db(), thread)?;
            }
            (Ok(true), Some(earlier)) => {
                let unused = project.open(thread).await?.unused();
                let _own = self.alone_with(thread).await;
                let db = store.db();
                if unused && thread_sets::bound(&db, thread)?.as_ref() == tried {
                    thread_sets::set(&db, thread, Some(&earlier))?;
                }
            }
            (Ok(true), None) => {}
            (Err(_), _) => {
                lock(&self.threads).removed.insert(thread.to_owned());
            }
        }
        self.wake();
        Ok(())
    }

    pub(crate) async fn follow(
        &self,
        client: &Client,
        store: &Store,
        changed: impl Fn(),
    ) -> Result<(), String> {
        let mut shell = client
            .stream("orchestration.subscribeShell", json!({}))
            .await?;
        self.wake();
        let (mut woken, mut next) = (false, None);
        let mut waited = BTreeMap::new();
        loop {
            let item = tokio::select! {
                item = shell.recv() => Some(item.ok_or("T3 ended the list of threads")?),
                () = self.wake.notified() => {
                    woken = true;
                    None
                }
                () = tokio::time::sleep_until(next.unwrap_or_else(Instant::now)),
                    if next.is_some() => None,
            };
            if let Some(item) = item {
                let unsure = lock(&self.threads).merge(&item);
                if unsure {
                    self.list(client).await?;
                }
            }
            if !lock(&self.threads).listed {
                continue;
            }
            if let Err(error) = self.drop_removed(client, store).await {
                eprintln!("meta: the sets of removed threads stay stored: {error}");
            }
            next = self.reconcile(client, store).await?;
            let waiting = lock(&self.threads).waiting();
            if std::mem::take(&mut woken) || waiting != waited {
                waited = waiting;
                changed();
            }
        }
    }

    async fn list(&self, client: &Client) -> Result<(), String> {
        let shell = crate::host::fresh_shell(client).await?;
        lock(&self.threads).merge(&shell);
        Ok(())
    }

    async fn drop_removed(&self, client: &Client, store: &Store) -> Result<(), String> {
        let removed = lock(&self.threads).removed.clone();
        if removed.is_empty() {
            return Ok(());
        }
        let archived = client
            .call("orchestration.getArchivedShellSnapshot", json!({}))
            .await?;
        let listed = crate::host::fresh_shell(client).await?;
        let kept: BTreeSet<String> = [&archived["threads"], &listed["snapshot"]["threads"]]
            .into_iter()
            .flat_map(crate::host::each)
            .map(id_of)
            .collect();
        let mut threads = lock(&self.threads);
        for thread in &removed {
            if threads.removed.contains(thread) && !kept.contains(thread) {
                self::removed(store, thread)?;
                threads.unanswered.remove(thread);
            }
            threads.removed.remove(thread);
        }
        Ok(())
    }

    pub(crate) async fn settle(&self, client: &Client, store: &Store) -> Result<(), String> {
        self.list(client).await?;
        self.renew(&mut lock(&self.threads), store)?;
        self.reconcile(client, store).await.map(drop)
    }

    pub(crate) async fn before_turn(
        &self,
        client: &Client,
        store: &Store,
        thread: &str,
    ) -> Result<(), String> {
        let knows = lock(&self.threads).knows(thread);
        if !knows {
            if store.gives_nothing(thread)? {
                return Ok(());
            }
            self.list(client).await?;
        }
        self.agree(client, store, thread, Need::NoMore).await
    }

    pub(crate) async fn before_answer(
        &self,
        client: &Client,
        store: &Store,
        thread: &str,
    ) -> Result<(), String> {
        let turn = self.before_turn(client, store, thread).await;
        turn.map_err(|error| format!("{ANSWERS} {error}"))
    }

    pub(crate) async fn before_workflow(
        &self,
        client: &Client,
        store: &Store,
        run: &str,
    ) -> Result<(), String> {
        for (thread, step) in workflows::threads(client, run).await? {
            let turn = self.before_turn(client, store, &thread).await;
            turn.map_err(|error| {
                format!("The workflow can go on in the thread of its step “{step}”. {error}")
            })?;
        }
        Ok(())
    }

    pub(crate) async fn begin(
        &self,
        store: &Store,
        project: &Project,
        using: Using,
        thread: &str,
        left: Option<Thread>,
        start: StartThread,
    ) -> Result<(), String> {
        let tools = || -> Result<_, String> {
            let (offered, bound) = store.offered_to(thread)?;
            Ok(offered.tools(&bound.unwrap_or_default()))
        };
        let given = tools()?;
        let launch = project.prepare(&using, thread, left, start, &given).await?;
        if launch.existing || launch.created && tools()? != given {
            let client = &project.client;
            self.list(client).await?;
            self.agree(client, store, thread, Need::Exactly).await?;
        }
        project.launch(using, thread, launch).await
    }

    async fn agree(
        &self,
        client: &Client,
        store: &Store,
        thread: &str,
        need: Need,
    ) -> Result<(), String> {
        let (mut own, mut asked) = (None, false);
        let (mut pushed, mut refused) = (None, None);
        loop {
            let wanted = {
                let mut threads = lock(&self.threads);
                self.renew(&mut threads, store)?;
                threads.wanted(thread)
            };
            let Some(wanted) = wanted else {
                return Ok(());
            };
            let asks = wanted.asks && !asked;
            let pushes = wanted.loses || need == Need::Exactly && !wanted.held;
            if !asks && !pushes {
                return Ok(());
            }
            if let Some(refusal) = refused {
                return Err(format!("{OWED} {refusal}"));
            }
            if own.is_none() {
                let alone = tokio::time::timeout(self.answer, self.alone_with(thread));
                own = Some(alone.await.map_err(|_| format!("{OWED} {SLOW}"))?);
            } else if asks {
                self.ask(client, store, thread).await;
                asked = true;
            } else {
                let again = pushed.as_ref() == Some(&wanted.tools);
                refused = match self.push(client, store, thread, wanted.tools.clone()).await {
                    Ok(()) => again.then(|| OTHERS.to_owned()),
                    Err(error) => Some(error),
                };
                pushed = Some(wanted.tools);
            }
        }
    }

    async fn ask(&self, client: &Client, store: &Store, thread: &str) {
        let asked = tools::inherited(client, store, thread, self.answer);
        let asked = tokio::time::timeout(self.answer, asked).await;
        let asked = asked.unwrap_or_else(|_| Err(SLOW_MAKER.to_owned()));
        if matches!(asked, Ok(Some(_))) {
            self.changes.fetch_add(1, Ordering::SeqCst);
        }
        let mut threads = lock(&self.threads);
        let Some(row) = threads.rows.get_mut(thread) else {
            return;
        };
        row.ask = match (asked, row.ask) {
            (Err(error), Some(ask)) => {
                if ask.pause.is_zero() {
                    eprintln!("meta: who made thread {thread} is unknown: {error}");
                }
                Some(ask.after(self.retry))
            }
            _ => None,
        };
    }

    async fn reconcile(&self, client: &Client, store: &Store) -> Result<Option<Instant>, String> {
        loop {
            let (idle, read) = {
                let mut threads = lock(&self.threads);
                if threads.read != self.changes.load(Ordering::SeqCst) {
                    self.renew(&mut threads, store)?;
                }
                let idle = threads.rows.iter().filter(|(_, row)| row.idle);
                let idle: Vec<_> = idle.map(|(thread, _)| thread.clone()).collect();
                (idle, threads.read)
            };
            let mut next: Option<Instant> = None;
            for thread in idle {
                let again = self.bring(client, store, &thread).await?;
                next = next.into_iter().chain(again).min();
            }
            if read == self.changes.load(Ordering::SeqCst) {
                return Ok(next);
            }
        }
    }

    async fn bring(
        &self,
        client: &Client,
        store: &Store,
        thread: &str,
    ) -> Result<Option<Instant>, String> {
        let (mut own, mut pushed) = (None, None);
        loop {
            let (wanted, ask, retry) = {
                let mut threads = lock(&self.threads);
                if threads.read != self.changes.load(Ordering::SeqCst) {
                    self.renew(&mut threads, store)?;
                }
                let Some(wanted) = threads.wanted(thread) else {
                    return Ok(None);
                };
                let Some(row) = threads.rows.get_mut(thread).filter(|row| row.idle) else {
                    return Ok(None);
                };
                if wanted.held {
                    row.retry = None;
                } else if row.retry.is_none() && pushed.as_ref() == Some(&wanted.tools) {
                    row.retry = Some(Instant::now() + self.retry);
                }
                let ask = row.ask.filter(|_| wanted.asks).map(|ask| ask.at);
                let retry = (!wanted.held).then_some(row.retry);
                (wanted, ask, retry)
            };
            let now = Instant::now();
            let asks = ask.is_some_and(|at| at <= now);
            let pushes = retry.is_some_and(|at| at.is_none_or(|at| at <= now));
            if !asks && !pushes {
                return Ok(ask.into_iter().chain(retry.flatten()).min());
            }
            if own.is_none() {
                own = Some(self.alone_with(thread).await);
            } else if asks {
                self.ask(client, store, thread).await;
            } else {
                pushed = Some(wanted.tools.clone());
                let refused = self.push(client, store, thread, wanted.tools).await.err();
                if let Some(error) = refused
                    && let Some(row) = lock(&self.threads).rows.get_mut(thread)
                {
                    if row.retry.is_none() {
                        eprintln!("meta: thread {thread} waits for its tools: {error}");
                    }
                    row.retry = Some(Instant::now() + self.retry);
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Need {
    NoMore,
    Exactly,
}

struct Wanted {
    tools: ToolChanges,
    held: bool,
    loses: bool,
    asks: bool,
}

#[derive(Default)]
struct Threads {
    read: u64,
    listed: bool,
    sequence: u64,
    rows: BTreeMap<String, Row>,
    unanswered: BTreeMap<String, Vec<ToolChanges>>,
    removed: BTreeSet<String>,
    offered: Offered,
    bound: BTreeMap<String, Binding>,
    brought: BTreeMap<String, Ceilings>,
}

impl Threads {
    fn renew(&mut self, store: &Store) -> Result<(), String> {
        self.offered = store.offered()?;
        if let Some(sets) = self.offered.sets.as_ref().filter(|_| self.listed) {
            let plain = self.rows.iter();
            let plain = plain.filter(|(_, row)| row.tools.is_empty() && !row.departed);
            let plain = plain.map(|(thread, _)| thread.as_str());
            thread_sets::bind_existing(&mut store.db(), sets, plain)?;
        }
        let db = store.db();
        self.bound = thread_sets::all(&db)?;
        self.brought = thread_sets::all_brought(&db)?;
        Ok(())
    }

    fn merge(&mut self, item: &Value) -> bool {
        let snapshot = &item["snapshot"];
        if snapshot.is_object() {
            let whole = item["resolvedRepositoryIdentityRoots"].is_null();
            if whole && sequence_of(&snapshot["snapshotSequence"]) >= self.sequence {
                self.list(snapshot);
            }
            return false;
        }
        let (thread, active) = (&item["thread"], item["location"] != "archive");
        let sequence = sequence_of(&item["sequence"]);
        let since = |id: &str| self.rows.get(id).map_or(self.sequence, |row| row.sequence);
        if thread.is_object() {
            let id = id_of(thread);
            if sequence < since(&id) {
                let said = active.then(|| row(thread, sequence, None));
                return self.rows.get(&id).map(Row::state) != said.as_ref().map(Row::state);
            }
            let before = self.rows.remove(&id);
            if active {
                self.removed.remove(&id);
                self.rows.insert(id, row(thread, sequence, before));
            }
        } else if active && let Some(removed) = item["threadId"].as_str() {
            let older = sequence < since(removed);
            self.removed.insert(removed.to_owned());
            if older {
                return self.rows.contains_key(removed);
            }
            self.rows.remove(removed);
        }
        false
    }

    fn list(&mut self, snapshot: &Value) {
        self.sequence = sequence_of(&snapshot["snapshotSequence"]);
        let mut before = std::mem::take(&mut self.rows);
        for thread in crate::host::each(&snapshot["threads"]) {
            let id = id_of(thread);
            let row = match before.remove(&id) {
                Some(newer) if newer.sequence > self.sequence => newer,
                before => row(thread, self.sequence, before),
            };
            self.rows.insert(id, row);
        }
        self.removed.extend(before.into_keys());
        self.listed = true;
    }

    fn knows(&self, thread: &str) -> bool {
        self.listed && self.rows.contains_key(thread)
    }

    fn reaches_lost(&self, thread: &str) -> bool {
        let row = self.rows.get(thread);
        row.is_some_and(|row| !row.idle || row.retry.is_some())
            && self.wanted(thread).is_some_and(|wanted| wanted.loses)
    }

    fn waiting(&self) -> BTreeMap<String, bool> {
        let threads = self.rows.keys();
        let wanted = threads.filter_map(|thread| Some((thread, self.wanted(thread)?)));
        let waiting = wanted.filter(|(_, wanted)| !wanted.held);
        waiting
            .map(|(thread, _)| (thread.clone(), self.reaches_lost(thread)))
            .collect()
    }

    fn tells(&mut self, thread: &str, tools: &ToolChanges) -> bool {
        let unanswered = self.unanswered.entry(thread.to_owned()).or_default();
        let only = unanswered.is_empty();
        if !unanswered.contains(tools) {
            unanswered.push(tools.clone());
        }
        only
    }

    fn took(&mut self, thread: &str, tools: &ToolChanges, sequence: u64) {
        self.unanswered.remove(thread);
        let row = self.rows.get_mut(thread);
        if let Some(row) = row.filter(|row| row.sequence <= sequence) {
            (row.tools, row.sequence, row.retry) = (tools.clone(), sequence, None);
        }
    }

    fn wanted(&self, thread: &str) -> Option<Wanted> {
        let row = self.rows.get(thread).filter(|row| !row.departed)?;
        let bound = self.bound.get(thread);
        let tools = match bound {
            Some(bound) => self.offered.tools(bound),
            None => {
                let tools = self.offered.unknown(&row.tools);
                match self.brought.get(thread) {
                    Some(limits) => self.offered.within(limits, tools),
                    None => tools,
                }
            }
        };
        let limited = tools.limited();
        let unanswered = self.unanswered.get(thread);
        let mut held = std::iter::once(&row.tools).chain(unanswered.into_iter().flatten());
        let sets = self.offered.sets.is_some();
        Some(Wanted {
            asks: bound.is_none() && limited && row.ask.is_some(),
            loses: held.any(|held| held.may_lose(&tools, sets)),
            held: unanswered.is_none() && row.tools == tools,
            tools,
        })
    }
}

#[derive(Clone, Copy)]
struct Ask {
    at: Instant,
    pause: Duration,
}

impl Default for Ask {
    fn default() -> Self {
        Self {
            at: Instant::now(),
            pause: Duration::ZERO,
        }
    }
}

impl Ask {
    fn after(self, retry: Duration) -> Self {
        let pause = (self.pause * 2).max(retry).min(LAST_RETRY);
        Self {
            at: Instant::now() + pause,
            pause,
        }
    }
}

struct Row {
    tools: ToolChanges,
    sequence: u64,
    idle: bool,
    departed: bool,
    ask: Option<Ask>,
    retry: Option<Instant>,
}

impl Row {
    fn state(&self) -> (&ToolChanges, bool) {
        (&self.tools, self.idle)
    }
}

fn sequence_of(value: &Value) -> u64 {
    value.as_u64().unwrap_or_default()
}

fn id_of(thread: &Value) -> String {
    thread["id"].as_str().unwrap_or_default().to_owned()
}

fn row(thread: &Value, sequence: u64, before: Option<Row>) -> Row {
    let tools = thread_sets::from_t3(&thread["toolOverrides"]);
    let idle = thread["handoff"].is_null() && !crate::thread_state::at_work(thread);
    let before = before.filter(|before| before.tools == tools && before.idle == idle);
    Row {
        ask: match &before {
            Some(before) => before.ask,
            None => Some(Ask::default()),
        },
        retry: before.and_then(|before| before.retry),
        tools,
        sequence,
        idle,
        departed: thread["handoff"]["state"] == "departed",
    }
}

pub(super) fn offered(shared: &Shared) -> Result<Offered, String> {
    shared.store.offered()
}

pub(super) async fn keep(shared: Arc<Shared>) {
    let mut stopping = shared.stopping.clone();
    loop {
        let following = shared
            .thread_sets
            .follow(&shared.host.client, &shared.store, || {
                agents::announce(&shared)
            });
        tokio::select! {
            Err(error) = following => {
                eprintln!("meta: the threads' capability sets wait: {error}");
            }
            _ = stopping.wait_for(|stop| *stop) => return,
        }
        tokio::select! {
            () = tokio::time::sleep(agents::RETRY) => {}
            _ = stopping.wait_for(|stop| *stop) => return,
        }
    }
}

pub(super) async fn branched(
    shared: &Shared,
    thread: &Thread,
    id: String,
    device: Option<Pairing>,
) -> Result<Value, String> {
    shared.device_threads.branch(thread.id(), &id, device)?;
    thread_sets::copy(&shared.store.db(), thread.id(), &id)?;
    note_begun(shared, thread, &id).await;
    shared.thread_sets.wake();
    to(id)
}

pub(super) async fn switch(
    shared: &Shared,
    thread: &Thread,
    choice: &SetChoice,
    changes: ToolChanges,
    turned: &BTreeMap<String, bool>,
) -> Result<(), String> {
    let threads = &shared.thread_sets;
    let switched = threads.switch(&shared.store, thread, choice, changes, turned);
    switched.await
}

pub(crate) struct Asked(());

pub(super) async fn before(shared: &Shared, begins: Begins<'_>) -> Result<Asked, String> {
    match begins {
        Begins::Nothing | Begins::Checked => {}
        Begins::Turn(thread) => before_turn(shared, thread).await?,
        Begins::Answer(thread) => {
            let (client, store) = (&shared.host.client, &shared.store);
            shared
                .thread_sets
                .before_answer(client, store, thread)
                .await?;
        }
        Begins::Workflow(run) => {
            let (client, store) = (&shared.host.client, &shared.store);
            shared
                .thread_sets
                .before_workflow(client, store, run)
                .await?;
        }
        Begins::Routine(id) => {
            let tasks = shared.host.scheduled_tasks().await?;
            before_run(shared, &scheduled_tasks::find(&tasks, id)?).await?;
        }
    }
    Ok(Asked(()))
}

pub(super) async fn before_turn(shared: &Shared, thread: &str) -> Result<(), String> {
    let (client, store) = (&shared.host.client, &shared.store);
    shared.thread_sets.before_turn(client, store, thread).await
}

pub(super) async fn before_run(shared: &Shared, task: &Value) -> Result<(), String> {
    let thread = task["threadId"].as_str();
    match thread.filter(|_| task["threadMode"] != "new_thread") {
        Some(thread) => before_turn(shared, thread).await,
        None => Ok(()),
    }
}

pub(super) async fn placed<'a>(
    shared: &'a Shared,
    project: &Project,
    requested: Option<&str>,
    device: Option<Pairing>,
) -> Result<(Starting<'a>, String, Option<Thread>), String> {
    let threads = &shared.device_threads;
    let reserved = requested.map(|id| threads.reserve(id)).transpose()?;
    let (id, left) = project.place(requested).await?;
    let mut starting = match reserved {
        Some(reserved) => reserved,
        None => threads.reserve(&id)?,
    };
    let exists = left.is_some()
        || device.is_some()
            && requested.is_some()
            && crate::host::thread_known(&project.client, &id).await?;
    starting.tie(device, exists)?;
    Ok((starting, id, left))
}

pub(super) async fn start(
    shared: &Arc<Shared>,
    project: &Project,
    start: StartThread,
    device: Option<Pairing>,
) -> Result<(String, Option<Thread>), String> {
    let using = project.client.using(&start.model.instance).await?;
    let (done, started) = oneshot::channel();
    let (own, project) = (shared.clone(), project.clone());
    carry::detach(shared, async move {
        let _ = done.send(launched(&own, &project, using, start, device).await);
    });
    let ended = |_| "Meta-Harness ended while the thread started.";
    started.await.map_err(ended)?
}

async fn launched(
    shared: &Shared,
    project: &Project,
    using: Using,
    start: StartThread,
    device: Option<Pairing>,
) -> Result<(String, Option<Thread>), String> {
    let (mut starting, id, left) = placed(shared, project, start.thread.as_deref(), device).await?;
    let error = match launch(shared, project, using, &id, left, start).await {
        Ok(thread) => return Ok((id, thread)),
        Err(error) => error,
    };
    if !crate::remote::answer_lost(&error)
        && crate::host::thread_known(&project.client, &id).await == Ok(false)
        && let Err(kept) = starting.undo()
    {
        eprintln!("meta: thread {id} stays with its device after a failed start: {kept}");
    }
    Err(error)
}

async fn launch(
    shared: &Shared,
    project: &Project,
    using: Using,
    id: &str,
    left: Option<Thread>,
    mut start: StartThread,
) -> Result<Option<Thread>, String> {
    let earlier = earlier(shared, id, left.as_ref()).await?;
    let changes = std::mem::take(&mut start.changes);
    let turned = changes.servers.clone();
    let bound = shared.store.rebind(id, |offered, earlier| {
        Ok(offered.switched(earlier, &start.set, changes, &turned))
    });
    shared.thread_sets.wake();
    let binding = bound?;
    let begun = shared
        .thread_sets
        .begin(&shared.store, project, using, id, left, start);
    if let Err(error) = begun.await {
        unlaunched(shared, project, id, binding.as_ref(), earlier).await;
        return Err(error);
    }
    Ok(match project.open_started(id).await {
        Ok(thread) => {
            note_begun(shared, &thread, id).await;
            Some(thread)
        }
        Err(error) => {
            eprintln!("meta: {error}");
            None
        }
    })
}

pub(super) async fn note_begun(shared: &Shared, thread: &Thread, id: &str) {
    if let Err(error) = begun(shared, thread, id).await {
        eprintln!("meta: the instruction sources of thread {id} are recorded later: {error}");
    }
}

pub(super) async fn begun(shared: &Shared, thread: &Thread, id: &str) -> Result<(), String> {
    let found = instructions(shared, thread, id).await?;
    instruction_sources::record(&shared.store.db(), id, &thread.folder(), &found)
}

async fn instructions(shared: &Shared, thread: &Thread, id: &str) -> Result<Vec<Found>, String> {
    let blocks = shared.store.current()?.blocks;
    let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, id)?;
    let folder = thread.folder();
    tokio::task::spawn_blocking(move || {
        instruction_sources::find(&blocks, Path::new(&folder), agent.as_ref())
    })
    .await
    .map_err(|error| error.to_string())
}

pub(super) fn carried(shared: &Shared, thread: &str) -> Result<Option<CarriedTools>, String> {
    let (offered, bound) = shared.store.offered_after(thread)?;
    let bound = bound.or_else(|| offered.sets.is_some().then(Binding::default));
    let follows = shared.store.follows()?;
    let given = thread_sets::only_given(&shared.store.db(), thread)?;
    let assumed = thread_sets::assumed(&shared.store.db(), thread)?;
    Ok(bound.map(|bound| CarriedTools {
        assumed,
        workspace: follows.map(|follows| follows.workspace).unwrap_or_default(),
        set: offered.set(&bound).map(|set| set.id.clone()),
        given,
        ceilings: offered.seen(&bound),
        changes: bound.changes,
    }))
}

pub(super) async fn arrive(
    shared: &Shared,
    thread: &Thread,
    carried: CarriedTools,
    adopting: bool,
) -> Result<Option<String>, String> {
    let (id, turn) = (thread.id(), thread.turns().len() as u64);
    begun(shared, thread, id).await?;
    let bound = shared.store.arrive(id, turn, carried, adopting)?;
    shared.thread_sets.wake();
    Ok(bound.and_then(|bound| bound.set))
}

pub(super) fn release_copy(shared: &Shared, thread: &str) -> Result<(), String> {
    thread_sets::empty_copy(&shared.store.db(), thread)?;
    shared.thread_sets.wake();
    Ok(())
}

pub(super) fn chosen(
    shared: &Shared,
    choice: &SetChoice,
    changes: ToolChanges,
) -> Result<ToolChanges, String> {
    let offered = offered(shared)?;
    let bound = offered.chosen(choice, changes).unwrap_or_default();
    Ok(offered.tools(&bound))
}

pub(super) async fn earlier(
    shared: &Shared,
    thread: &str,
    left: Option<&Thread>,
) -> Result<Option<Binding>, String> {
    let mut threads = lock(&shared.thread_sets.threads);
    threads.removed.remove(thread);
    let earlier = thread_sets::earlier(&shared.store.db(), thread)?;
    Ok(left.map(|_| earlier.unwrap_or_default()))
}

pub(super) async fn unlaunched(
    shared: &Shared,
    project: &Project,
    thread: &str,
    tried: Option<&Binding>,
    earlier: Option<Binding>,
) {
    let sets = &shared.thread_sets;
    let restored = sets.unlaunched(&shared.store, project, thread, tried, earlier);
    if let Err(error) = restored.await {
        eprintln!("meta: thread {thread} keeps the set of a launch that failed: {error}");
    }
}

pub(super) async fn counted(shared: &Shared) -> Result<BTreeMap<String, u64>, String> {
    let listed = shared.host.threads().await?;
    let listed = listed.into_iter().map(|listed| listed.thread.id).collect();
    thread_sets::counted(&shared.store.db(), &listed)
}

pub(super) fn removed(store: &Store, thread: &str) -> Result<(), String> {
    let db = store.db();
    instruction_sources::forget(&db, thread)?;
    if unfinished_moves::unfinished(&db, thread)?.is_some() {
        return Ok(());
    }
    unfinished_moves::forget(&db, thread)?;
    thread_sets::drop_removed(&db, thread)
}

pub(super) fn limits_hold(shared: &Shared) -> Result<bool, String> {
    Ok(offered(shared)?.holds_limits())
}

pub(super) fn forget(shared: &Shared, thread: &str) -> Result<(), String> {
    let db = shared.store.db();
    unfinished_moves::tell(&db, thread, State::Done, "")?;
    instruction_sources::forget(&db, thread)?;
    thread_sets::forget(&db, thread)
}

pub(crate) fn set_missing(turn: u64) -> ChatItem {
    ChatItem {
        id: ItemId(u32::MAX.into()),
        turn: TurnId(turn),
        kind: ItemKind::SystemNotice,
        detail: ItemDetail::Notice {
            warning: false,
            sign_in: None,
        },
        text: "This thread's capability set is not on this agent host. It continues with No set."
            .to_owned(),
        status: None,
        duration_ms: None,
        at_ms: None,
        attached: Default::default(),
        place: None,
    }
}

pub(crate) fn tell_missing(items: &mut Vec<ChatItem>, reaches_start: bool, later: u64, turn: u64) {
    if later <= turn {
        return;
    }
    let last = items.iter().rposition(|item| item.turn.0 <= turn);
    if let Some(at) = last.map(|at| at + 1).or(reaches_start.then_some(0)) {
        items.insert(at, set_missing(turn));
    }
}

pub(super) async fn page(shared: &Shared, thread: &Thread, cursor: &str) -> Result<Value, String> {
    let (mut page, later) = thread.earlier(cursor).await?;
    if let Some(turn) = thread_sets::notice(&shared.store.db(), thread.id())? {
        tell_missing(&mut page.items, page.cursor.is_none(), later, turn);
    }
    to(page)
}

pub(super) async fn described(
    shared: &Shared,
    thread: &Thread,
    mut snapshot: Snapshot,
) -> Result<Value, String> {
    snapshot.tools = shared.thread_sets.shown(&shared.store, thread)?;
    if let Some(turn) = thread_sets::notice(&shared.store.db(), thread.id())? {
        let reaches_start = snapshot.earlier.is_none();
        tell_missing(&mut snapshot.transcript, reaches_start, u64::MAX, turn);
    }
    let found = instructions(shared, thread, thread.id()).await?;
    snapshot.instructions =
        instruction_sources::since_start(&shared.store.db(), thread.id(), &thread.folder(), found)?;
    to(snapshot)
}
