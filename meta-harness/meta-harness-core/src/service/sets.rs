use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{Mutex, Notify, oneshot};
use tokio::time::Instant;

use super::{Shared, agents, carry, carry::LAST_RETRY, to, tools};
use crate::device_threads::{Pairing, Starting};
use crate::instruction_sources::{self, Found};
use crate::store::Store;
use crate::t3::{Client, Using};
use crate::thread_sets::{self, Binding, MARK, Offered};
use crate::unfinished_moves::{self, State};
use crate::util::TIMEOUT;
use crate::{
    CarriedTools, Ceilings, ChatItem, ItemDetail, ItemId, ItemKind, Project, SetChoice, Snapshot,
    StartThread, Thread, ToolChanges, TurnId,
};

const OWED: &str = "This thread lost access to some tools, which takes effect only once its work \
                    has ended and no message is queued. Wait or stop it, delete its queued \
                    messages, then try again.";
const MOVED: &str = "The tools of this agent host changed just now. Try again.";

pub(crate) struct ThreadSets {
    threads: Mutex<Threads>,
    renewed: AtomicBool,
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
            threads: Mutex::default(),
            renewed: AtomicBool::default(),
            wake: Notify::default(),
            answer,
            retry,
        }
    }

    pub(crate) fn wake(&self) {
        self.renewed.store(false, Ordering::SeqCst);
        self.wake.notify_one();
    }

    pub(crate) async fn switch(
        &self,
        store: &Store,
        thread: &Thread,
        choice: &SetChoice,
        changes: ToolChanges,
        turned: &BTreeMap<String, bool>,
    ) -> Result<(), String> {
        let mut threads = self.threads.lock().await;
        let (offered, earlier) = store.offered_after(thread.id())?;
        let binding = offered.switched(earlier.as_ref(), choice, changes, turned);
        let tools = offered.tools(&binding.clone().unwrap_or_default());
        let sequence = thread.set_tools(&tools).await?;
        if let Some(row) = threads.rows.get_mut(thread.id()) {
            (row.tools, row.sequence) = (tools, sequence);
        }
        self.wake();
        let stored = store.rebind(thread.id(), |now, bound| {
            if bound == earlier.as_ref() && now.servers == offered.servers {
                Ok(binding)
            } else {
                Err(MOVED.to_owned())
            }
        });
        stored.map(|_| ())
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
                let _switching = self.threads.lock().await;
                let db = store.db();
                if unused && thread_sets::bound(&db, thread)?.as_ref() == tried {
                    thread_sets::set(&db, thread, Some(&earlier))?;
                }
            }
            (Ok(true), None) => {}
            (Err(_), _) => {
                self.threads.lock().await.removed.insert(thread.to_owned());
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
            let mut threads = self.threads.lock().await;
            if let Some(item) = item {
                let unsure = threads.merge(&item);
                if unsure {
                    threads.merge(&crate::host::fresh_shell(client).await?);
                }
            }
            if !threads.listed {
                continue;
            }
            if let Err(error) = threads.drop_removed(client, store).await {
                eprintln!("meta: the sets of removed threads stay stored: {error}");
            }
            next = self.reconcile(client, store, &mut threads, None).await?;
            if std::mem::take(&mut woken) {
                changed();
            }
        }
    }

    pub(crate) async fn settle(&self, client: &Client, store: &Store) -> Result<(), String> {
        let mut threads = self.threads.lock().await;
        threads.merge(&crate::host::fresh_shell(client).await?);
        self.renewed.store(false, Ordering::SeqCst);
        self.reconcile(client, store, &mut threads, None).await?;
        Ok(())
    }

    pub(crate) async fn before_turn(
        &self,
        client: &Client,
        store: &Store,
        thread: &str,
    ) -> Result<(), String> {
        let mut threads = self.threads.lock().await;
        if !threads.listed || !threads.rows.contains_key(thread) {
            threads.merge(&crate::host::fresh_shell(client).await?);
        }
        let Some(row) = threads.rows.get_mut(thread).filter(|row| !row.departed) else {
            return Ok(());
        };
        row.owes = None;
        row.retry = None;
        if let Some(ask) = &mut row.ask {
            ask.at = Instant::now();
        }
        self.reconcile(client, store, &mut threads, Some(thread))
            .await?;
        match &threads.rows[thread].owes {
            Some(refusal) => Err(format!("{OWED} {refusal}")),
            None => Ok(()),
        }
    }

    async fn reconcile(
        &self,
        client: &Client,
        store: &Store,
        threads: &mut Threads,
        only: Option<&str>,
    ) -> Result<Option<Instant>, String> {
        'renewed: loop {
            if !self.renewed.swap(true, Ordering::SeqCst) {
                threads
                    .renew(store)
                    .inspect_err(|_| self.renewed.store(false, Ordering::SeqCst))?;
            }
            let mut next: Option<Instant> = None;
            let (offered, bound) = (&threads.offered, &threads.bound);
            let due = |thread: &str, row: &Row| only.map_or(row.idle, |only| thread == only);
            let rows = threads.rows.iter_mut();
            for (thread, row) in rows.filter(|(thread, row)| due(thread, row)) {
                let wanted = match bound.get(thread) {
                    Some(bound) => offered.tools(bound),
                    None => {
                        let mut wanted = offered.unknown(&row.tools);
                        if let Some(limits) = threads.brought.get(thread) {
                            wanted = offered.within(limits, wanted);
                        }
                        let limited = wanted.servers.keys().any(|name| name.contains(MARK));
                        if let Some(ask) = row.ask.filter(|ask| limited && ask.at <= Instant::now())
                        {
                            match tools::inherited(client, store, thread, self.answer).await {
                                Ok(Some(_)) => {
                                    self.renewed.store(false, Ordering::SeqCst);
                                    continue 'renewed;
                                }
                                Ok(None) => row.ask = None,
                                Err(error) => {
                                    if ask.pause.is_zero() {
                                        eprintln!(
                                            "meta: who made thread {thread} is unknown: {error}"
                                        );
                                    }
                                    row.ask = Some(ask.after(self.retry));
                                }
                            }
                        }
                        next = next
                            .into_iter()
                            .chain(row.ask.filter(|_| limited).map(|ask| ask.at))
                            .min();
                        wanted
                    }
                };
                if wanted == row.tools {
                    (row.owes, row.retry) = (None, None);
                    continue;
                }
                let due = row.retry.is_none_or(|at| at <= Instant::now());
                if due {
                    match thread_sets::push(client, thread, &wanted).await {
                        Ok(sequence) => {
                            (row.tools, row.sequence) = (wanted, sequence);
                            (row.owes, row.retry) = (None, None);
                        }
                        Err(error) => {
                            if row.retry.is_none() {
                                eprintln!("meta: thread {thread} waits for its tools: {error}");
                            }
                            row.owes = (!row.tools.only_grows_to(&wanted)).then_some(error);
                            row.retry = Some(Instant::now() + self.retry);
                        }
                    }
                    if !self.renewed.load(Ordering::SeqCst) {
                        continue 'renewed;
                    }
                }
                next = next.into_iter().chain(row.retry).min();
            }
            return Ok(next);
        }
    }
}

#[derive(Default)]
struct Threads {
    listed: bool,
    sequence: u64,
    rows: BTreeMap<String, Row>,
    removed: BTreeSet<String>,
    offered: Offered,
    bound: BTreeMap<String, Binding>,
    brought: BTreeMap<String, Ceilings>,
}

impl Threads {
    fn renew(&mut self, store: &Store) -> Result<(), String> {
        self.offered = store.offered()?;
        if let Some(sets) = &self.offered.sets {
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

    async fn drop_removed(&mut self, client: &Client, store: &Store) -> Result<(), String> {
        if self.removed.is_empty() {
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
        for thread in self.removed.difference(&kept) {
            removed(store, thread)?;
        }
        self.removed.clear();
        Ok(())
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
    owes: Option<String>,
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
        owes: None,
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

pub(super) async fn before_turn(shared: &Shared, thread: &str) -> Result<(), String> {
    let (client, store) = (&shared.host.client, &shared.store);
    shared.thread_sets.before_turn(client, store, thread).await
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
    let tools = tools(shared, id)?;
    if let Err(error) = project.launch(using, id, left, start, &tools).await {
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

pub(super) fn tools(shared: &Shared, thread: &str) -> Result<ToolChanges, String> {
    let (offered, bound) = shared.store.offered_to(thread)?;
    Ok(offered.tools(&bound.unwrap_or_default()))
}

pub(super) async fn earlier(
    shared: &Shared,
    thread: &str,
    left: Option<&Thread>,
) -> Result<Option<Binding>, String> {
    let mut threads = shared.thread_sets.threads.lock().await;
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
    let (offered, bound) = shared.store.offered_to(thread.id())?;
    snapshot.tools = offered.shown(bound.as_ref(), &thread.tools());
    if let Some(turn) = thread_sets::notice(&shared.store.db(), thread.id())? {
        let reaches_start = snapshot.earlier.is_none();
        tell_missing(&mut snapshot.transcript, reaches_start, u64::MAX, turn);
    }
    let found = instructions(shared, thread, thread.id()).await?;
    snapshot.instructions =
        instruction_sources::since_start(&shared.store.db(), thread.id(), &thread.folder(), found)?;
    to(snapshot)
}
