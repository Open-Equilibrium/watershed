use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::{Mutex, Notify};

use super::{Shared, agents, to};
use crate::api::ThreadCall;
use crate::store::Store;
use crate::t3::Client;
use crate::thread_sets::{self, Binding, Offered};
use crate::{Project, Snapshot, StartThread, Thread, ToolChanges};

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
        let db = store.db();
        match binding {
            Some(binding) => thread_sets::bind(&db, thread, binding)?,
            None => thread_sets::forget(&db, thread)?,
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
        let mut rows = None;
        let (mut offered, mut bound) = (Offered::default(), BTreeMap::new());
        let (mut stale, mut waiting) = (true, false);
        loop {
            tokio::select! {
                item = shell.recv() => {
                    merge(&mut rows, &item.ok_or("T3 ended the list of threads")?);
                }
                () = self.wake.notified() => stale = true,
                () = tokio::time::sleep(agents::RETRY), if waiting => {}
            }
            let Some(rows) = &mut rows else { continue };
            if stale {
                offered = store.current()?.into();
                if let Some(sets) = &offered.sets {
                    thread_sets::bind_existing(&mut store.db(), sets, plain(rows))?;
                }
                bound = thread_sets::all(&store.db())?;
            }
            waiting = self
                .reconcile(client, store, &offered, &bound, rows)
                .await?;
            if std::mem::take(&mut stale) {
                changed();
            }
        }
    }

    async fn reconcile(
        &self,
        client: &Client,
        store: &Store,
        offered: &Offered,
        bound: &BTreeMap<String, Binding>,
        rows: &mut BTreeMap<String, Row>,
    ) -> Result<bool, String> {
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

fn merge(rows: &mut Option<BTreeMap<String, Row>>, item: &Value) {
    let id = |thread: &Value| thread["id"].as_str().unwrap_or_default().to_owned();
    if item["snapshot"].is_object() {
        let threads = crate::host::each(&item["snapshot"]["threads"]);
        *rows = Some(threads.map(|thread| (id(thread), row(thread))).collect());
    }
    let Some(rows) = rows else { return };
    if item["thread"].is_object() && item["location"] == "active" {
        rows.insert(id(&item["thread"]), row(&item["thread"]));
    } else if item["thread"].is_object() {
        rows.remove(&id(&item["thread"]));
    } else if item["location"] != "archive" {
        rows.remove(item["threadId"].as_str().unwrap_or_default());
    }
}

fn plain(rows: &BTreeMap<String, Row>) -> impl Iterator<Item = &str> {
    let plain = rows.iter().filter(|(_, row)| row.tools.is_empty());
    plain.map(|(thread, _)| thread.as_str())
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
            let bound = thread_sets::bound(&shared.store.db(), thread.id())?;
            if let Some(bound) = bound {
                thread_sets::bind(&shared.store.db(), &id, &bound)?;
                shared.thread_sets.wake();
            }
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
    let tools = bind(shared, &offered, &id, binding)?;
    project.launch_as(id, left, start, &tools).await
}

pub(super) fn bind(
    shared: &Shared,
    offered: &Offered,
    thread: &str,
    binding: Option<Binding>,
) -> Result<ToolChanges, String> {
    let Some(binding) = binding else {
        return Ok(ToolChanges::default());
    };
    thread_sets::bind(&shared.store.db(), thread, &binding)?;
    shared.thread_sets.wake();
    Ok(offered.tools(&binding))
}

pub(super) fn described(
    shared: &Shared,
    thread: &Thread,
    mut snapshot: Snapshot,
) -> Result<Value, String> {
    let bound = thread_sets::bound(&shared.store.db(), thread.id())?;
    snapshot.tools = offered(shared)?.shown(bound.as_ref(), &thread.tools());
    to(snapshot)
}
