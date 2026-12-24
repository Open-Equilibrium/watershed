use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::OwnedMutexGuard;

use super::{Shared, agents, carry, sets};
use crate::Permissions;
use crate::agents::{AgentCarry, AgentChangeKind, NewAgent, Snapshot};
use crate::arrival::{self, Arrival, Change};
use crate::hosts::Access;
use crate::thread::Thread;

pub(super) async fn adopt(
    shared: &Arc<Shared>,
    root: &str,
    thread: &Thread,
    carry: AgentCarry,
    caller: Access,
) -> Result<(), String> {
    let serial = shared.agents.serial.clone().lock_owned().await;
    let (agent, acknowledged) = {
        let db = shared.store.db();
        (
            crate::agents::of_thread(&db, &shared.home, thread.id())?,
            arrival::acknowledged(&db, thread.id(), &carry.handoff)?,
        )
    };
    if acknowledged {
        if let Some(agent) = agent.filter(|agent| !shared.agents.watches(&agent.id)) {
            begin(shared, agent.id, serial).await;
        }
        return Ok(());
    }
    if agent.is_some() {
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
    if let Err(error) = place(shared, root, thread, &id, carry, permissions).await {
        if let Err(kept) = discard(shared, thread, &id).await {
            eprintln!("meta: the refused agent {id} stays recorded as arriving: {kept}");
        }
        return Err(error);
    }
    begin(shared, id, serial).await;
    Ok(())
}

async fn begin(shared: &Arc<Shared>, id: String, serial: OwnedMutexGuard<()>) {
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

pub(super) async fn adopted(
    shared: &Arc<Shared>,
    thread: &Thread,
    handoff: &str,
) -> Result<bool, String> {
    let _serial = shared.agents.serial.lock().await;
    let unfinished = {
        let db = shared.store.db();
        if arrival::acknowledged(&db, thread.id(), handoff)? {
            return Ok(true);
        }
        if arrival::may_be_forgotten(&db, thread.id())? {
            return Err("Whether this move arrived here is no longer known.".to_owned());
        }
        arrival::unfinished(&db, thread.id())?
    };
    if let Some(id) = unfinished {
        discard(shared, thread, &id).await?;
    }
    Ok(false)
}

async fn place(
    shared: &Arc<Shared>,
    root: &str,
    thread: &Thread,
    id: &str,
    mut carry: AgentCarry,
    permissions: Permissions,
) -> Result<(), String> {
    let title = if carry.named { &carry.title } else { "" };
    let mut files = std::mem::take(&mut carry.files);
    if !title.is_empty() {
        crate::agents::retitle(&mut files, title);
    }
    let (held, agent) = (shared.clone(), id.to_owned());
    let instructions =
        agents::blocking(move || arrival::place_memory(&held.store, &held.home, &agent, &files))
            .await?;
    let (routines, expired) =
        place_routines(shared, thread, id, &carry.routines, permissions).await?;
    let changes = arrived_changes(id, &carry, &routines, &expired);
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
    let seen = Snapshot {
        instructions,
        routines,
        fresh: false,
    };
    let arrival = Arrival {
        id,
        thread: thread.id(),
        new: &new,
        title,
        icon: &carry.icon,
        set: set.as_deref(),
        handoff: &carry.handoff,
        seen: &seen,
        changes,
    };
    arrival::finish(&mut db, arrival)
}

fn arrived_changes(
    id: &str,
    carry: &AgentCarry,
    placed: &[Value],
    expired: &[Value],
) -> Vec<Change> {
    let ids: Vec<String> = carry
        .paused
        .iter()
        .filter_map(|index| Some(arrival::routine_id(id, *index, carry.routines.get(*index)?)))
        .collect();
    let paused = placed
        .iter()
        .filter(|task| ids.iter().any(|id| task["id"] == id.as_str()))
        .map(|task| {
            let mut before = task.clone();
            before["enabled"] = json!(true);
            let (before, after) = (Some(before.to_string()), Some(task.to_string()));
            (AgentChangeKind::RoutineChanged, before, after)
        });
    let removed = expired.iter().map(|task| {
        (
            AgentChangeKind::RoutineRemoved,
            Some(task.to_string()),
            None,
        )
    });
    paused.chain(removed).collect()
}

async fn place_routines(
    shared: &Shared,
    thread: &Thread,
    id: &str,
    carried: &[Value],
    permissions: Permissions,
) -> Result<(Vec<Value>, Vec<Value>), String> {
    let there = stored(shared).await?;
    let copies = arrival::routines(&shared.store.db(), id)?;
    let mut untouched = Vec::new();
    for copy in &copies {
        match there.iter().find(|task| task["id"] == copy.id.as_str()) {
            Some(task) if arrival::unchanged(task, &copy.written) => untouched.push(task),
            Some(task) => return Err(edited(task)),
            None => {}
        }
    }
    let (expired, wanted): (Vec<Value>, Vec<Value>) = carried
        .iter()
        .enumerate()
        .map(|(index, routine)| {
            let mut copy = crate::agents::adopted_routine(routine, permissions);
            copy["id"] = json!(arrival::routine_id(id, index, routine));
            arrival::as_written(&thread.bind_routine(&copy))
        })
        .filter(|routine| {
            let ran = |copy| arrival::used_up(copy, routine, crate::store::now_ms());
            there.iter().any(|task| task["id"] == routine["id"]) || !copies.iter().any(ran)
        })
        .partition(|routine| {
            !untouched.contains(&routine) && crate::agents::expired(routine, crate::store::now_ms())
        });
    let mut expired: Vec<Value> = expired.iter().map(crate::agents::routine_copy).collect();
    for task in untouched.iter().filter(|task| !wanted.contains(task)) {
        let routine = task["id"].as_str().unwrap_or_default();
        thread.remove_routine(routine).await?;
        arrival::forget_routine(&shared.store.db(), id, routine)?;
    }
    let mut placed = Vec::new();
    for routine in &wanted {
        if untouched.contains(&routine) {
            arrival::settle_routine(&shared.store.db(), id, routine)?;
            placed.push(crate::agents::routine_copy(routine));
            continue;
        }
        arrival::begin_routine(&shared.store.db(), id, routine)?;
        let saved = match thread.store_routine(routine).await {
            Err(_) if crate::agents::expired(routine, crate::store::now_ms()) => {
                let id_there = routine["id"].as_str().unwrap_or_default();
                arrival::forget_routine(&shared.store.db(), id, id_there)?;
                expired.push(crate::agents::routine_copy(routine));
                continue;
            }
            saved => saved?,
        };
        arrival::settle_routine(&shared.store.db(), id, &arrival::as_written(&saved))?;
        placed.push(crate::agents::routine_copy(&saved));
    }
    Ok((placed, expired))
}

async fn discard(shared: &Arc<Shared>, thread: &Thread, id: &str) -> Result<(), String> {
    let mut kept = Vec::new();
    kept.extend(discard_routines(shared, thread, id).await.err());
    let (held, agent) = (shared.clone(), id.to_owned());
    let memory = agents::blocking(move || arrival::discard_memory(&held.store, &held.home, &agent));
    kept.extend(memory.await.err());
    kept.extend(sets::release_copy(shared, thread.id()).err());
    let db = shared.store.db();
    if kept.is_empty() && arrival::routines(&db, id)?.is_empty() {
        arrival::end(&db, id)
    } else if kept.is_empty() {
        Ok(())
    } else {
        Err(kept.join("; "))
    }
}

async fn discard_routines(shared: &Shared, thread: &Thread, id: &str) -> Result<(), String> {
    let copies = arrival::routines(&shared.store.db(), id)?;
    if copies.is_empty() {
        return Ok(());
    }
    let there = stored(shared).await?;
    let mut kept = Vec::new();
    for copy in copies {
        let gone = match there.iter().find(|task| task["id"] == copy.id.as_str()) {
            Some(task) if arrival::unchanged(task, &copy.written) => {
                thread.remove_routine(&copy.id).await
            }
            Some(task) => Err(edited(task)),
            None if arrival::ran(&copy, crate::store::now_ms()) => continue,
            None if copy.settled => Ok(()),
            None => Err(format!(
                "T3 did not confirm the routine {}",
                copy.written["title"]
            )),
        };
        let gone = gone.and_then(|()| arrival::forget_routine(&shared.store.db(), id, &copy.id));
        kept.extend(gone.err());
    }
    if kept.is_empty() {
        Ok(())
    } else {
        Err(kept.join("; "))
    }
}

async fn stored(shared: &Shared) -> Result<Vec<Value>, String> {
    let list = shared.host.scheduled_tasks().await?;
    Ok(crate::host::each(&list["tasks"])
        .map(arrival::as_written)
        .collect())
}

fn edited(task: &Value) -> String {
    format!(
        "The routine {} copied by an earlier try was changed on this host. Remove it there to let \
         the agent arrive.",
        task["title"]
    )
}
