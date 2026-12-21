use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::{Mutex, Notify};

use super::{Shared, agents, to};
use crate::api::ThreadCall;
use crate::instruction_sources::{self, Found};
use crate::store::Store;
use crate::t3::Client;
use crate::thread_sets::{self, Binding, Offered};
use crate::{
    CarriedTools, ChatItem, ItemDetail, ItemId, ItemKind, Project, SetChoice, Snapshot,
    StartThread, Thread, ToolChanges, TurnId,
};

#[derive(Default)]
pub(crate) struct ThreadSets {
    serial: Mutex<()>,
    wake: Notify,
}

impl ThreadSets {
    pub(crate) fn wake(&self) {
        self.wake.notify_one();
    }

    pub(crate) async fn switch(
        &self,
        client: &Client,
        store: &Store,
        offered: &Offered,
        thread: &str,
        binding: Option<&Binding>,
    ) -> Result<(), String> {
        let _serial = self.serial.lock().await;
        let tools = binding
            .map(|bound| offered.tools(bound))
            .unwrap_or_default();
        thread_sets::push(client, thread, &tools).await?;
        thread_sets::set(&store.db(), thread, binding)?;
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
        let mut threads = Threads::default();
        let (mut stale, mut waiting) = (true, false);
        loop {
            tokio::select! {
                item = shell.recv() => {
                    threads.merge(&item.ok_or("T3 ended the list of threads")?);
                }
                () = self.wake.notified() => stale = true,
                () = tokio::time::sleep(agents::RETRY), if waiting => {}
            }
            if !threads.listed {
                continue;
            }
            if stale {
                threads.renew(store)?;
            }
            waiting = self.reconcile(client, store, &mut threads).await?;
            if std::mem::take(&mut stale) {
                changed();
            }
        }
    }

    pub(crate) async fn settle(&self, client: &Client, store: &Store) -> Result<(), String> {
        let mut threads = Threads::default();
        threads.merge(&crate::host::shell_snapshot(client).await?);
        threads.renew(store)?;
        self.reconcile(client, store, &mut threads).await?;
        Ok(())
    }

    async fn reconcile(
        &self,
        client: &Client,
        store: &Store,
        threads: &mut Threads,
    ) -> Result<bool, String> {
        let Threads {
            rows,
            offered,
            bound,
            ..
        } = threads;
        let mut waiting = false;
        for (thread, row) in rows.iter_mut().filter(|(_, row)| row.idle) {
            let differs = |bound: &Binding| offered.tools(bound) != row.tools;
            if !bound.get(thread).is_some_and(differs) {
                continue;
            }
            let _serial = self.serial.lock().await;
            let Some(bound) = thread_sets::bound(&store.db(), thread)? else {
                continue;
            };
            let wanted = offered.tools(&bound);
            match thread_sets::push(client, thread, &wanted).await {
                Ok(()) => row.tools = wanted,
                Err(_) => waiting = true,
            }
        }
        Ok(waiting)
    }
}

#[derive(Default)]
struct Threads {
    listed: bool,
    rows: BTreeMap<String, Row>,
    offered: Offered,
    bound: BTreeMap<String, Binding>,
}

impl Threads {
    fn renew(&mut self, store: &Store) -> Result<(), String> {
        self.offered = store.current()?.into();
        if let Some(sets) = &self.offered.sets {
            let plain = self.rows.iter().filter(|(_, row)| row.tools.is_empty());
            let plain = plain.map(|(thread, _)| thread.as_str());
            thread_sets::bind_existing(&mut store.db(), sets, plain)?;
        }
        self.bound = thread_sets::all(&store.db())?;
        Ok(())
    }

    fn merge(&mut self, item: &Value) {
        let id = |thread: &Value| thread["id"].as_str().unwrap_or_default().to_owned();
        let (thread, active) = (&item["thread"], item["location"] != "archive");
        if item["snapshot"].is_object() {
            let threads = crate::host::each(&item["snapshot"]["threads"]);
            self.rows = threads.map(|thread| (id(thread), row(thread))).collect();
            self.listed = true;
        } else if thread.is_object() && active {
            self.rows.insert(id(thread), row(thread));
        } else if thread.is_object() {
            self.rows.remove(&id(thread));
        } else if active && let Some(removed) = item["threadId"].as_str() {
            self.rows.remove(removed);
        }
    }
}

struct Row {
    tools: ToolChanges,
    idle: bool,
}

fn row(thread: &Value) -> Row {
    let free = |key: &str| thread[key].is_null();
    Row {
        tools: thread_sets::from_t3(&thread["toolOverrides"]),
        idle: [
            "activeRunId",
            "activityRunStatus",
            "pendingRuntimeRequest",
            "handoff",
        ]
        .into_iter()
        .all(free),
    }
}

pub(super) fn offered(shared: &Shared) -> Result<Offered, String> {
    Ok(shared.store.current()?.into())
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

pub(super) async fn call(
    shared: &Shared,
    thread: &Thread,
    call: ThreadCall,
) -> Result<Value, String> {
    match call {
        ThreadCall::Snapshot => described(shared, thread, thread.snapshot()),
        ThreadCall::SetTools { set, changes } => {
            let offered = offered(shared)?;
            let binding = offered.chosen(&set, changes);
            to(switch(shared, thread, &offered, binding.as_ref()).await?)
        }
        ThreadCall::Fork { turn, thread: id } => {
            let id = thread.fork(turn, id).await?;
            thread_sets::copy(&shared.store.db(), thread.id(), &id)?;
            begun(shared, thread, &id)?;
            shared.thread_sets.wake();
            to(id)
        }
        _ => Err("This thread operation has nothing to do with its tools.".to_owned()),
    }
}

pub(super) async fn switch(
    shared: &Shared,
    thread: &Thread,
    offered: &Offered,
    binding: Option<&Binding>,
) -> Result<(), String> {
    let (client, store) = (&shared.host.client, &shared.store);
    let tools = &shared.thread_sets;
    tools
        .switch(client, store, offered, thread.id(), binding)
        .await
}

pub(super) async fn start(
    shared: &Shared,
    project: &Project,
    mut start: StartThread,
) -> Result<Thread, String> {
    let (id, left) = project.place(start.thread.as_deref()).await?;
    let offered = offered(shared)?;
    let changes = std::mem::take(&mut start.changes);
    let binding = offered.chosen(&start.set, changes);
    thread_sets::set(&shared.store.db(), &id, binding.as_ref())?;
    shared.thread_sets.wake();
    let tools = tools(shared, &id)?;
    let thread = project.launch_as(id, left, start, &tools).await?;
    begun(shared, &thread, thread.id())?;
    Ok(thread)
}

pub(super) fn begun(shared: &Shared, thread: &Thread, id: &str) -> Result<(), String> {
    let found = instructions(shared, thread, id)?;
    instruction_sources::record(&shared.store.db(), id, &thread.folder(), &found)
}

fn instructions(shared: &Shared, thread: &Thread, id: &str) -> Result<Vec<Found>, String> {
    let blocks = shared.store.current()?.blocks;
    let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, id)?;
    let folder = thread.folder();
    let found = instruction_sources::find(&blocks, Path::new(&folder), agent.as_ref());
    Ok(found)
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
        changes: bound.changes,
    }))
}

pub(super) fn arrive(
    shared: &Shared,
    thread: &Thread,
    mut carried: CarriedTools,
) -> Result<Option<String>, String> {
    let (current, follows) = (shared.store.current()?, shared.store.follows()?);
    let ToolChanges { skills, servers } = &mut carried.changes;
    skills.retain(|name, _| current.blocks.skills.contains_key(name));
    servers.retain(|name, _| current.blocks.mcp_servers.contains_key(name));
    let offered = Offered::from(current);
    let workspace = follows.as_ref().map(|follows| follows.workspace.as_str());
    let (id, turn) = (thread.id(), thread.snapshot().turns.len() as u64);
    begun(shared, thread, id)?;
    let db = shared.store.db();
    thread_sets::arrive(&db, &offered, workspace, id, turn, carried)?;
    shared.thread_sets.wake();
    Ok(thread_sets::bound(&db, id)?.and_then(|bound| bound.set))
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

pub(super) fn forget(shared: &Shared, thread: &str) -> Result<(), String> {
    instruction_sources::forget(&shared.store.db(), thread)?;
    thread_sets::forget(&shared.store.db(), thread)
}

fn set_missing(turn: u64) -> ChatItem {
    ChatItem {
        id: ItemId(u32::MAX.into()),
        turn: TurnId(turn),
        kind: ItemKind::SystemNotice,
        detail: ItemDetail::Notice { warning: false },
        text: "This thread's capability set is not on this agent host. It continues with No set."
            .to_owned(),
        status: None,
        duration_ms: None,
    }
}

pub(super) fn described(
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
    let found = instructions(shared, thread, thread.id())?;
    snapshot.instructions =
        instruction_sources::since_start(&shared.store.db(), thread.id(), &thread.folder(), found)?;
    to(snapshot)
}
