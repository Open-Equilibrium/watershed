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
use crate::store::{Store, failed};
use crate::t3::Client;
use crate::thread_sets::{self, Binding, MARK, Offered};
use crate::util::TIMEOUT;
use crate::{
    CarriedTools, ChatItem, ItemDetail, ItemId, ItemKind, Project, SetChoice, Snapshot,
    StartThread, Thread, ToolChanges, TurnId,
};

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
        let offered = store.offered()?;
        let earlier = thread_sets::bound(&store.db(), thread.id())?;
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
    ) -> Result<bool, String> {
        let never_ran = match (project.is_listed(thread).await, earlier) {
            (Ok(false), _) => {
                instruction_sources::forget(&store.db(), thread)?;
                thread_sets::forget(&store.db(), thread)?;
                true
            }
            (Ok(true), Some(earlier)) => {
                let unused = project.open(thread).await?.unused();
                let _switching = self.threads.lock().await;
                let db = store.db();
                if unused && thread_sets::bound(&db, thread)?.as_ref() == tried {
                    thread_sets::set(&db, thread, Some(&earlier))?;
                }
                unused
            }
            (Ok(true), None) => project.open(thread).await?.unused(),
            (Err(_), _) => {
                self.threads.lock().await.removed.insert(thread.to_owned());
                false
            }
        };
        self.wake();
        Ok(never_ran)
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
            next = self.reconcile(client, store, &mut threads).await?;
            if std::mem::take(&mut woken) {
                changed();
            }
        }
    }

    pub(crate) async fn settle(&self, client: &Client, store: &Store) -> Result<(), String> {
        let mut threads = self.threads.lock().await;
        threads.merge(&crate::host::fresh_shell(client).await?);
        self.renewed.store(false, Ordering::SeqCst);
        self.reconcile(client, store, &mut threads).await?;
        Ok(())
    }

    async fn reconcile(
        &self,
        client: &Client,
        store: &Store,
        threads: &mut Threads,
    ) -> Result<Option<Instant>, String> {
        'renewed: loop {
            if !self.renewed.swap(true, Ordering::SeqCst) {
                threads
                    .renew(store)
                    .inspect_err(|_| self.renewed.store(false, Ordering::SeqCst))?;
            }
            let mut next: Option<Instant> = None;
            let (offered, bound) = (&threads.offered, &threads.bound);
            for (thread, row) in threads.rows.iter_mut().filter(|(_, row)| row.idle) {
                let wanted = match bound.get(thread) {
                    Some(bound) => offered.tools(bound),
                    None => {
                        let wanted = offered.unknown(&row.tools);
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
                    row.retry = None;
                    continue;
                }
                let due = row.retry.is_none_or(|at| at <= Instant::now());
                if due {
                    match thread_sets::push(client, thread, &wanted).await {
                        Ok(sequence) => {
                            (row.tools, row.sequence, row.retry) = (wanted, sequence, None);
                        }
                        Err(error) => {
                            if row.retry.is_none() {
                                eprintln!("meta: thread {thread} waits for its tools: {error}");
                            }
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
}

impl Threads {
    fn renew(&mut self, store: &Store) -> Result<(), String> {
        self.offered = store.offered()?;
        if let Some(sets) = &self.offered.sets {
            let plain = self.rows.iter().filter(|(_, row)| row.tools.is_empty());
            let plain = plain.map(|(thread, _)| thread.as_str());
            thread_sets::bind_existing(&mut store.db(), sets, plain)?;
        }
        self.bound = thread_sets::all(&store.db())?;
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
    let free = |key: &str| thread[key].is_null();
    let tools = thread_sets::from_t3(&thread["toolOverrides"]);
    let idle = [
        "activeRunId",
        "activityRunStatus",
        "pendingRuntimeRequest",
        "handoff",
    ]
    .into_iter()
    .all(free)
        && crate::host::each(&thread["pendingBackgroundTasks"])
            .next()
            .is_none();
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
            && crate::host::thread_exists(&project.client, &id).await?;
    starting.tie(device, exists)?;
    Ok((starting, id, left))
}

pub(super) async fn start(
    shared: &Arc<Shared>,
    project: &Project,
    start: StartThread,
    device: Option<Pairing>,
) -> Result<(String, Option<Thread>), String> {
    let (done, started) = oneshot::channel();
    let (own, project) = (shared.clone(), project.clone());
    carry::detach(shared, async move {
        let _ = done.send(launched(&own, &project, start, device).await);
    });
    let ended = |_| "Meta-Harness ended while the thread started.";
    started.await.map_err(ended)?
}

async fn launched(
    shared: &Shared,
    project: &Project,
    start: StartThread,
    device: Option<Pairing>,
) -> Result<(String, Option<Thread>), String> {
    let (mut starting, id, left) = placed(shared, project, start.thread.as_deref(), device).await?;
    let (error, never_ran) = match launch(shared, project, &id, left, start).await {
        Ok(thread) => return Ok((id, thread)),
        Err(failed) => failed,
    };
    if never_ran && let Err(kept) = starting.undo() {
        eprintln!("meta: thread {id} stays with its device after a failed start: {kept}");
    }
    Err(error)
}

async fn launch(
    shared: &Shared,
    project: &Project,
    id: &str,
    left: Option<Thread>,
    mut start: StartThread,
) -> Result<Option<Thread>, (String, bool)> {
    let unsent = |error| (error, true);
    let earlier = earlier(shared, id, left.as_ref()).await.map_err(unsent)?;
    let changes = std::mem::take(&mut start.changes);
    let turned = changes.servers.clone();
    let bound = shared.store.rebind(id, |offered, earlier| {
        Ok(offered.switched(earlier, &start.set, changes, &turned))
    });
    shared.thread_sets.wake();
    let binding = bound.map_err(unsent)?;
    let tools = tools(shared, id).map_err(unsent)?;
    if let Err(error) = project.launch(id, left, start, &tools).await {
        let never_ran = unlaunched(shared, project, id, binding.as_ref(), earlier).await;
        let never_ran = never_ran && !crate::remote::answer_lost(&error);
        return Err((error, never_ran));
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
    let offered = offered(shared)?;
    let (Some(follows), Some(_)) = (shared.store.follows()?, &offered.sets) else {
        return Ok(None);
    };
    let bound = thread_sets::bound(&shared.store.db(), thread)?;
    Ok(bound.map(|bound| CarriedTools {
        workspace: follows.workspace,
        set: offered.set(&bound).map(|set| set.id.clone()),
        ceilings: offered.seen(&bound),
        changes: bound.changes,
    }))
}

pub(super) async fn arrive(
    shared: &Shared,
    thread: &Thread,
    mut carried: CarriedTools,
    adopting: bool,
) -> Result<Option<String>, String> {
    let (current, follows) = (shared.store.current()?, shared.store.follows()?);
    let ToolChanges { skills, servers } = &mut carried.changes;
    skills.retain(|name, _| current.blocks.skills.contains_key(name));
    servers.retain(|name, _| current.blocks.mcp_servers.contains_key(name));
    let offered = offered(shared)?;
    let workspace = follows.as_ref().map(|follows| follows.workspace.as_str());
    let (id, turn) = (thread.id(), thread.snapshot().turns.len() as u64);
    begun(shared, thread, id).await?;
    let mut db = shared.store.db();
    let tx = db.transaction().map_err(failed)?;
    let copy = thread_sets::bound(&tx, id)?;
    thread_sets::drop_copy(&tx, id)?;
    let own = thread_sets::bound(&tx, id)?.is_some();
    if let Some(copy) = copy.filter(|_| !own) {
        carried.ceilings.extend(copy.ceilings);
    }
    thread_sets::arrive(&tx, &offered, workspace, id, turn, carried)?;
    if adopting && !own {
        thread_sets::mark_copy(&tx, id)?;
    }
    let bound = thread_sets::bound(&tx, id)?;
    tx.commit().map_err(failed)?;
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
    let bound = thread_sets::bound(&shared.store.db(), thread)?.unwrap_or_default();
    Ok(offered(shared)?.tools(&bound))
}

pub(super) async fn earlier(
    shared: &Shared,
    thread: &str,
    left: Option<&Thread>,
) -> Result<Option<Binding>, String> {
    let mut threads = shared.thread_sets.threads.lock().await;
    threads.removed.remove(thread);
    let bound = thread_sets::bound(&shared.store.db(), thread)?;
    Ok(left.map(|_| bound.unwrap_or_default()))
}

pub(super) async fn unlaunched(
    shared: &Shared,
    project: &Project,
    thread: &str,
    tried: Option<&Binding>,
    earlier: Option<Binding>,
) -> bool {
    let sets = &shared.thread_sets;
    let restored = sets.unlaunched(&shared.store, project, thread, tried, earlier);
    restored.await.unwrap_or_else(|error| {
        eprintln!("meta: thread {thread} keeps the set of a launch that failed: {error}");
        false
    })
}

pub(super) async fn counted(shared: &Shared) -> Result<BTreeMap<String, u64>, String> {
    let listed = shared.host.threads().await?;
    let listed = listed.into_iter().map(|listed| listed.thread.id).collect();
    thread_sets::counted(&shared.store.db(), &listed)
}

pub(super) fn removed(store: &Store, thread: &str) -> Result<(), String> {
    instruction_sources::forget(&store.db(), thread)?;
    thread_sets::drop_removed(&store.db(), thread)
}

pub(super) fn forget(shared: &Shared, thread: &str) -> Result<(), String> {
    instruction_sources::forget(&shared.store.db(), thread)?;
    thread_sets::forget(&shared.store.db(), thread)
}

fn set_missing(turn: u64) -> ChatItem {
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
    }
}

pub(super) async fn described(
    shared: &Shared,
    thread: &Thread,
    mut snapshot: Snapshot,
) -> Result<Value, String> {
    let bound = thread_sets::bound(&shared.store.db(), thread.id())?;
    snapshot.tools = offered(shared)?.shown(bound.as_ref(), &thread.tools());
    if let Some(turn) = thread_sets::notice(&shared.store.db(), thread.id())? {
        let before = |item: &ChatItem| item.turn.0 <= turn;
        let at = snapshot.transcript.iter().rposition(before);
        snapshot
            .transcript
            .insert(at.map_or(0, |at| at + 1), set_missing(turn));
    }
    let found = instructions(shared, thread, thread.id()).await?;
    snapshot.instructions =
        instruction_sources::since_start(&shared.store.db(), thread.id(), &thread.folder(), found)?;
    to(snapshot)
}
