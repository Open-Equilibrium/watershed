use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::OwnedMutexGuard;

use super::{Shared, agents, carry, sets, transfer};
use crate::Permissions;
use crate::agents::{AgentCarry, CarriedChange, NewAgent};
use crate::arrival::{self, Arrival};
use crate::hosts::Access;
use crate::store::Store;
use crate::thread::Thread;

pub(super) async fn adopt(
    shared: &Arc<Shared>,
    root: &str,
    thread: &Thread,
    carry: AgentCarry,
    caller: Access,
    job: &str,
    serial: OwnedMutexGuard<()>,
) -> Result<(), String> {
    if crate::agents::of_thread(&shared.store.db(), &shared.home, thread.id())?.is_some() {
        return Err("This thread already has an agent.".to_owned());
    }
    let id = {
        let db = shared.store.db();
        if carry.named {
            crate::agents::check_name(&carry.name)?;
            if !carry.title.is_empty() {
                crate::agents::check_title(&carry.title)?;
            }
        }
        crate::agents::check_icon(&carry.icon)?;
        arrival::begin(&db, thread.id())?
    };
    let permissions = carry.permissions.min(caller.permissions());
    if let Err(error) = place(shared, root, thread, &id, carry, permissions, job).await {
        if let Err(kept) = discard(shared, thread, &id).await {
            eprintln!("meta: the refused agent {id} stays recorded as arriving: {kept}");
        }
        return Err(error);
    }
    begin(shared, id, serial).await;
    Ok(())
}

pub(super) async fn begin(shared: &Arc<Shared>, id: String, serial: OwnedMutexGuard<()>) {
    let own = shared.clone();
    let begun = carry::detach(shared, async move {
        let _serial = serial;
        own.settle_threads().await;
        own.thread_sets.wake();
        own.agents.start(&own, &id);
        agents::announce(&own);
    });
    let _ = begun.await;
}

pub(super) const FORGOTTEN: &str = "Whether this move arrived here is no longer known.";

pub(super) async fn adopted(
    session: &super::Session,
    destination: transfer::Destination,
    handoff: &str,
    job: &str,
) -> Result<bool, String> {
    let shared = &session.shared;
    let thread = &destination.thread;
    let (client, access) = (&*session.client, session.caller.access());
    let paired = session.since.ok_or(super::REFUSED_CALL)?;
    let thread_id = thread.id().to_owned();
    let asked = (job, &*thread_id, handoff);
    let unfinished = {
        let db = shared.store.db();
        let receipt =
            arrival::transfer::receipt(&db, thread.id(), handoff, client, paired, access)?;
        if arrival::acknowledged(&db, thread.id(), handoff)? {
            return Ok(true);
        }
        if receipt == Some(arrival::AutomationTransferStatus::Failed) {
            return arrival::transfer::refuse(&db, asked, client, paired, access).map(|()| false);
        }
        arrival::transfer::idle(&db, thread.id())?;
        if receipt.is_none() && arrival::may_be_forgotten(&db, thread.id())? {
            return Err(FORGOTTEN.to_owned());
        }
        arrival::transfer::check_arrival(&db, thread.id(), handoff)?
    };
    if let Some(id) = unfinished {
        let own = shared.clone();
        transfer::run(shared, async move {
            let destination = destination;
            discard(&own, &destination.thread, &id).await
        })
        .await?;
    }
    let db = shared.store.db();
    arrival::transfer::refuse(&db, asked, client, paired, access).map(|()| false)
}

async fn place(
    shared: &Arc<Shared>,
    root: &str,
    thread: &Thread,
    id: &str,
    mut carry: AgentCarry,
    permissions: Permissions,
    job: &str,
) -> Result<(), String> {
    agents::apply_arrival_ceiling(thread, permissions).await?;
    let title = if carry.named { &carry.title } else { "" };
    let mut files = std::mem::take(&mut carry.files);
    if !title.is_empty() {
        crate::agents::retitle(&mut files, title);
    }
    let (held, agent) = (shared.clone(), id.to_owned());
    let instructions =
        agents::blocking(move || arrival::place_memory(&held.store, &held.home, &agent, &files))
            .await?;
    let routines = place_routines(&shared.store, thread, id, &carry.routines, permissions).await?;
    let waiting = arrived_waiting(id, &carry, &routines, permissions)?;
    let set = match carry.set.take() {
        Some(tools) => sets::arrive(shared, thread, tools, true).await?,
        None => {
            sets::release_copy(shared, thread.id())?;
            None
        }
    };
    let mut db = shared.store.db();
    let name = if carry.named {
        Some(crate::agents::free_name(&db, &shared.home, &carry.name)?)
    } else {
        None
    };
    let new = NewAgent {
        name,
        root: root.to_owned(),
        model: carry.model.clone(),
        permissions,
        instructions: String::new(),
        request: None,
        thread: None,
        set: Default::default(),
    };
    let arrival = Arrival {
        job,
        id,
        thread: thread.id(),
        new: &new,
        title,
        icon: &carry.icon,
        set: set.as_deref(),
        handoff: &carry.handoff,
        instructions,
        routines,
        waiting,
    };
    arrival::finish(&mut db, arrival)
}

pub(crate) fn arrived_waiting(
    id: &str,
    carry: &AgentCarry,
    placed: &[Value],
    permissions: Permissions,
) -> Result<Vec<CarriedChange>, String> {
    let mut waiting = Vec::new();
    for change in &carry.waiting {
        let mut here = change.clone();
        let before = agents::routine_text(change.kind, &change.before)?;
        let after = agents::routine_text(change.kind, &change.after)?;
        if before.is_some() || after.is_some() {
            let (before, after) =
                waiting_here(id, placed, permissions, (before, after), change.applies);
            here.before = before.map(|task| task.to_string());
            here.after = after.map(|task| task.to_string());
        }
        waiting.push(here);
    }
    Ok(waiting)
}

fn waiting_here(
    id: &str,
    placed: &[Value],
    permissions: Permissions,
    (before, after): (Option<Value>, Option<Value>),
    applies: bool,
) -> (Option<Value>, Option<Value>) {
    let adopted = |task: &Value| {
        let mut copy = crate::agents::adopted_routine(task, permissions);
        copy["id"] = json!(arrival::routine_id(id, 0, task));
        copy["createdAt"] = task["createdAt"].clone();
        crate::agents::remembered_routine(&copy)
    };
    let Some(before) = before else {
        let after = after.map(|task| {
            let mut proposed = adopted(&task);
            if !applies {
                proposed["createdAt"] = Value::Null;
            }
            proposed
        });
        return (None, after);
    };
    let expected = adopted(&before);
    let local = placed.iter().find(|task| task["id"] == expected["id"]);
    let Some(local) = local.filter(|_| applies) else {
        return (Some(expected), after.as_ref().map(adopted));
    };
    let after = after.map(|after| {
        let (wanted, mut copy) = (adopted(&after), local.clone());
        for key in ["title", "prompt", "schedule"] {
            copy[key] = wanted[key].clone();
        }
        if after["enabled"] != before["enabled"] {
            copy["enabled"] = wanted["enabled"].clone();
        }
        copy
    });
    (Some(local.clone()), after)
}

pub(crate) async fn place_routines(
    store: &Store,
    thread: &Thread,
    id: &str,
    carried: &[Value],
    permissions: Permissions,
) -> Result<Vec<Value>, String> {
    let wanted: Vec<Value> = carried
        .iter()
        .enumerate()
        .map(|(index, routine)| {
            let mut copy = crate::agents::adopted_routine(routine, permissions);
            copy["id"] = json!(arrival::routine_id(id, index, routine));
            thread.bind_recreated(&copy)
        })
        .collect();
    let ids = wanted
        .iter()
        .filter_map(|task| task["id"].as_str().map(str::to_owned));
    let ids: Vec<String> = ids.collect();
    let mut earlier = arrival::copies(&store.db(), id)?;
    earlier.retain(|earlier| !ids.contains(earlier));
    arrival::set_copies(&store.db(), id, &[&*ids, &*earlier].concat())?;
    remove_copies(thread, &earlier).await?;
    let mut placed = Vec::new();
    for mut routine in wanted {
        let before = std::mem::replace(&mut routine["enabled"], json!(false));
        let saved = thread.store_routine(&routine).await?;
        let known = crate::agents::routine_identity(&saved).is_some();
        let kept = ["id", "threadId", "enabled"];
        if !known || kept.iter().any(|key| saved[key] != routine[key]) {
            return Err(arrival::UNCONFIRMED.into());
        }
        let mut copy = crate::agents::remembered_routine(&saved);
        copy["enabled"] = before;
        placed.push(copy);
    }
    Ok(placed)
}

pub(crate) async fn remove_copies(thread: &Thread, ids: &[String]) -> Result<(), String> {
    let list = thread.task_list().await?;
    for task in crate::thread::details::bound(&list, thread.id()) {
        if let Some(id) = ids.iter().find(|id| task["id"] == id.as_str()) {
            thread.remove_routine(id).await?;
        }
    }
    Ok(())
}

async fn discard(shared: &Arc<Shared>, thread: &Thread, id: &str) -> Result<(), String> {
    let copies = arrival::copies(&shared.store.db(), id)?;
    let routines = remove_copies(thread, &copies).await;
    let (held, agent) = (shared.clone(), id.to_owned());
    let memory = agents::blocking(move || arrival::discard_memory(&held.store, &held.home, &agent));
    let kept = [
        routines.err(),
        memory.await.err(),
        sets::release_copy(shared, thread.id()).err(),
    ];
    let kept: Vec<String> = kept.into_iter().flatten().collect();
    if kept.is_empty() {
        arrival::transfer::release(&shared.store.db(), thread.id(), id)
    } else {
        Err(kept.join("; "))
    }
}
