use crate::database::failed;
use rusqlite::Connection;
use serde_json::{Value, json};

use super::Shared;
use super::agents::{
    Watchers, announce, existing, restore, routine_json, routine_mode, routines_of,
};
use crate::agents::{self, Agent, AgentChangeKind, Found, Snapshot, Unreverted};
use crate::store::Store;
use crate::thread::TurnStatus;
use crate::{Permissions, Thread, arrival};

const FIELDS: [&str; 4] = ["title", "prompt", "enabled", "schedule"];

#[derive(Default)]
pub(crate) struct Review {
    pub held: Vec<Unreverted>,
    pub beside: Vec<Found>,
    pub kept: Vec<Found>,
}

fn routine_of(change: &Found) -> Result<Option<Value>, String> {
    if matches!(
        change.0,
        AgentChangeKind::Name | AgentChangeKind::Instructions
    ) {
        return Ok(None);
    }
    routine_json(if change.1.is_some() {
        &change.1
    } else {
        &change.2
    })
}

fn same_task(left: &Value, right: &Value) -> bool {
    let identity = agents::routine_identity(left);
    identity.is_some() && identity == agents::routine_identity(right)
}

fn pending_for<'a>(
    pending: &'a [Unreverted],
    change: &Found,
) -> Result<Option<&'a Unreverted>, String> {
    let task = routine_of(change)?;
    for earlier in pending
        .iter()
        .filter(|earlier| earlier.change.0 == change.0)
    {
        let same = match (&task, routine_of(&earlier.change)?) {
            (Some(task), Some(earlier)) => same_task(task, &earlier),
            (None, None) => true,
            _ => false,
        };
        if same {
            return Ok(Some(earlier));
        }
    }
    Ok(None)
}

pub(crate) fn review(
    agent: &Agent,
    seen: &Snapshot,
    now: &Snapshot,
    pending: &[Unreverted],
    all: bool,
    turn: Option<u64>,
) -> Result<Review, String> {
    let body = |text: &str| agents::with_heading(text, "");
    let unreverted_text = pending.iter().any(|earlier| {
        let (kind, before, _) = &earlier.change;
        *kind == AgentChangeKind::Instructions
            && body(before.as_deref().unwrap_or_default()) == body(&seen.instructions)
    });
    let mut review = Review::default();
    for change in agents::differences(seen, now) {
        let (kind, before, after) = &change;
        if *kind == AgentChangeKind::Name && after.as_deref() == Some(agent.title.as_str()) {
            continue;
        }
        let earlier = pending_for(pending, &change)?;
        let mut target = before.clone();
        let holds = match kind {
            AgentChangeKind::Name | AgentChangeKind::Instructions => all || unreverted_text,
            AgentChangeKind::RoutineAdded | AgentChangeKind::RoutineRemoved => {
                all || earlier.is_some()
            }
            AgentChangeKind::RoutineChanged => {
                let approved = routine_json(before)?.ok_or("Missing Automation.")?;
                let live = routine_json(after)?.ok_or("Missing Automation.")?;
                let fields = unresolved(&approved, &live, earlier, all)?;
                if !fields.is_empty() {
                    let rolled_back = rolled_back(&approved, &live, &fields);
                    let mut beside = rolled_back.clone();
                    if fields.contains(&"enabled") {
                        beside["enabled"] = approved["enabled"].clone();
                    }
                    review
                        .beside
                        .extend(agents::routine_change(Some(&approved), &beside));
                    target = Some(rolled_back.to_string());
                }
                !fields.is_empty()
            }
        };
        if holds {
            review.held.push(Unreverted {
                turn: earlier.map_or(turn, |earlier| earlier.turn),
                recorded: earlier.and_then(|earlier| earlier.recorded),
                target,
                change,
            });
        } else {
            review.kept.push(change);
        }
    }
    Ok(review)
}

fn unresolved(
    approved: &Value,
    live: &Value,
    earlier: Option<&Unreverted>,
    all: bool,
) -> Result<Vec<&'static str>, String> {
    let run = match earlier {
        Some(earlier) => routine_json(&earlier.target)?.zip(routine_json(&earlier.change.2)?),
        None => None,
    };
    let by_run = |key: &str| {
        run.as_ref().is_some_and(|(target, after)| {
            after[key] == live[key] && (target[key] != after[key] || after[key] == false)
        })
    };
    Ok(FIELDS
        .into_iter()
        .filter(|key| approved[*key] != live[*key] && (all || by_run(key)))
        .collect())
}

fn rolled_back(approved: &Value, live: &Value, fields: &[&str]) -> Value {
    let mut target = live.clone();
    for key in fields {
        target[*key] = approved[*key].clone();
    }
    if fields.contains(&"enabled") {
        target["enabled"] = json!(live["enabled"] == true && approved["enabled"] == true);
    }
    target
}

pub(crate) fn cap(
    held: &mut [Unreverted],
    pending: &[Unreverted],
    ceiling: Permissions,
) -> Result<(), String> {
    for change in held {
        let (AgentChangeKind::RoutineChanged | AgentChangeKind::RoutineRemoved, before, after) =
            &change.change
        else {
            continue;
        };
        let mut target = routine_json(&change.target)?.ok_or("Missing Automation.")?;
        let mut mode = routine_mode(&target)?.min(ceiling);
        let earlier = match pending_for(pending, &change.change)? {
            Some(earlier) => routine_json(&earlier.target)?,
            None => None,
        };
        let known = [routine_json(before)?, routine_json(after)?, earlier];
        for other in known.iter().flatten() {
            mode = mode.min(routine_mode(other)?);
        }
        target["runtimeMode"] = json!(mode.mode());
        change.target = Some(target.to_string());
    }
    Ok(())
}

pub(crate) fn undoing(pending: &Unreverted) -> Found {
    let (kind, _, after) = &pending.change;
    (*kind, pending.target.clone(), after.clone())
}

pub(super) fn persist(
    shared: &Shared,
    agent: &Agent,
    held: &mut [Unreverted],
) -> Result<(), String> {
    let mut db = shared.store.db();
    agents::set_unreverted(&db, &agent.id, held)?;
    let tx = db.transaction().map_err(failed)?;
    keep_record(&tx, agent, held)?;
    agents::set_unreverted(&tx, &agent.id, held)?;
    tx.commit().map_err(failed)
}

pub(crate) fn keep_record(
    db: &Connection,
    agent: &Agent,
    held: &mut [Unreverted],
) -> Result<(), String> {
    let known = agents::changes(db, &agent.id)?;
    for change in held {
        let undoing = undoing(change);
        let (kind, before, after) = &undoing;
        if let Some(record) = change.recorded {
            agents::refresh(db, record, before, after)?;
            continue;
        }
        let same = known.iter().find(|known| {
            known.held
                && (!known.undone || (known.thread == agent.thread && known.turn == change.turn))
                && (&known.kind, &known.before, &known.after) == (kind, before, after)
        });
        change.recorded = Some(match same {
            Some(same) => same.id,
            None => agents::record(db, &agent.id, &agent.thread, change.turn, true, undoing)?,
        });
    }
    Ok(())
}

pub(crate) fn last_known(
    approved: &[Value],
    listed: Option<&[Value]>,
    pending: &[Unreverted],
) -> Result<Vec<Value>, String> {
    let mut last = Vec::new();
    for task in approved {
        let listed = listed.unwrap_or_default();
        let listed = listed.iter().find(|listed| same_task(listed, task));
        let shown = listed.filter(|listed| FIELDS.iter().any(|key| listed[*key] != task[*key]));
        if let Some(shown) = shown {
            last.push(shown.clone());
            continue;
        }
        let mut now = Some(listed.unwrap_or(task).clone());
        for earlier in pending {
            let (_, before, after) = &earlier.change;
            let Some(before) = routine_of(&(earlier.change.0, before.clone(), None))? else {
                continue;
            };
            if same_task(&before, task) {
                let run = routine_json(after)?.map(|after| edited_since(&before, after, task));
                now = match (run, listed) {
                    (Some(run), Some(listed)) => Some(restricted(run, listed)?),
                    (run, _) => run,
                };
            }
        }
        last.extend(now);
    }
    let added = listed.unwrap_or_default().iter().cloned();
    let mut added: Vec<Value> = added.collect();
    for earlier in pending {
        if earlier.change.0 == AgentChangeKind::RoutineAdded {
            added.extend(routine_json(&earlier.change.2)?);
        }
    }
    for task in added {
        let known = approved.iter().chain(&last);
        if !known.into_iter().any(|known| known["id"] == task["id"]) {
            last.push(task);
        }
    }
    Ok(last)
}

fn restricted(mut run: Value, listed: &Value) -> Result<Value, String> {
    let mode = routine_mode(&run)?.min(routine_mode(listed)?);
    run["runtimeMode"] = json!(mode.mode());
    if listed["gateScript"].is_string() {
        run["gateScript"] = listed["gateScript"].clone();
    }
    Ok(run)
}

fn edited_since(before: &Value, mut run: Value, approved: &Value) -> Value {
    let keys = agents::ROUTINE_KEYS.iter();
    for key in keys.chain(&agents::OPTIONAL_ROUTINE_KEYS) {
        if before[*key] != approved[*key] {
            run[*key] = approved[*key].clone();
        }
    }
    run
}

pub(super) fn at_rest(
    store: &Store,
    watchers: &Watchers,
    agent: &str,
    thread: &str,
) -> Result<Option<Thread>, String> {
    let Some(followed) = watchers.followed(agent, thread) else {
        return Ok(None);
    };
    let noticed = agents::noticed(&store.db(), agent, thread)?;
    let rests = followed.idle() && noticed.is_some_and(|noticed| last_turn(&followed) <= noticed);
    Ok(rests.then_some(followed))
}

pub(super) fn besides_open(
    seen: &[Value],
    now: &[Value],
    pending: &[Unreverted],
) -> Result<Vec<Value>, String> {
    let mut open = Vec::new();
    for pending in pending {
        open.extend(routine_of(&pending.change)?);
    }
    let is_open = |task: &&Value| open.iter().any(|open| open["id"] == task["id"]);
    let settled = now.iter().filter(|task| !is_open(task));
    Ok(settled
        .chain(seen.iter().filter(is_open))
        .cloned()
        .collect())
}

pub(super) async fn reviewed(shared: &Shared, agent: &Agent) -> Result<bool, String> {
    let pending = !agents::unreverted(&shared.store.db(), &agent.id)?.is_empty();
    if arrival::open(&shared.store.db(), &agent.id)? {
        return Ok(true);
    }
    match existing(shared, &agent.root, &agent.thread).await {
        Ok(Some(thread)) => Ok(!pending && !unreviewed_run(shared, agent, &thread)?),
        Err(_) if pending => Ok(false),
        Err(error) if crate::host::thread_exists(&shared.host.client, &agent.thread).await? => {
            Err(error)
        }
        Ok(None) | Err(_) => Ok(take_back_without_thread(shared, agent).is_ok()),
    }
}

fn unreviewed_run(shared: &Shared, agent: &Agent, thread: &Thread) -> Result<bool, String> {
    let noticed = agents::noticed(&shared.store.db(), &agent.id, thread.id())?;
    let pending = agents::unreverted(&shared.store.db(), &agent.id)?;
    let compared = pending.iter().map(|pending| pending.turn);
    let compared = compared.chain(noticed).flatten().max();
    Ok(thread.ran_a_routine_after(compared.unwrap_or_default()))
}

pub(super) fn take_back_without_thread(shared: &Shared, agent: &Agent) -> Result<(), String> {
    let pending = agents::unreverted(&shared.store.db(), &agent.id)?;
    let unreviewed = match shared.agents.followed(&agent.id, &agent.thread) {
        Some(thread) => unreviewed_run(shared, agent, &thread)?,
        None => true,
    };
    if pending.is_empty() && !unreviewed {
        return Ok(());
    }
    let mut seen = agents::seen(&shared.store.db(), &agent.id)?;
    let listed = shared.agents.listed(&agent.id);
    let last = Snapshot {
        instructions: agents::instructions(agent)?,
        routines: last_known(&seen.routines, listed.as_deref(), &pending)?,
    };
    let mut review = review(agent, &seen, &last, &pending, unreviewed, None)?;
    cap(&mut review.held, &pending, agent.permissions)?;
    let held: Vec<Found> = review.held.iter().map(undoing).collect();
    if !held.is_empty() {
        let mut db = shared.store.db();
        let tx = db.transaction().map_err(failed)?;
        keep_record(&tx, agent, &mut review.held)?;
        for change in review.beside {
            agents::record(&tx, &agent.id, &agent.thread, None, false, change)?;
        }
        let instructions = std::mem::take(&mut seen.instructions);
        seen = baseline(seen, &held);
        seen.instructions = instructions;
        agents::set_seen(&tx, &agent.id, &seen)?;
        agents::set_unreverted(&tx, &agent.id, &review.held)?;
        tx.commit().map_err(failed)?;
    }
    if held
        .iter()
        .any(|(kind, ..)| *kind == AgentChangeKind::Instructions)
    {
        agents::write_instructions(agent, &seen.instructions)?;
    }
    shared.agents.relist(&agent.id, |listed| {
        let last = Snapshot {
            routines: std::mem::take(listed),
            ..Default::default()
        };
        *listed = baseline(last, &held).routines;
    });
    agents::forget_noticed(&shared.store.db(), &agent.id)?;
    agents::set_unreverted(&shared.store.db(), &agent.id, &[])?;
    announce(shared);
    Ok(())
}

pub(super) async fn notice(
    shared: &Shared,
    agent: &Agent,
    thread: &Thread,
    turn: Option<u64>,
) -> Result<(), String> {
    let now = snapshot(agent, thread).await?;
    if !thread.exists().await? {
        return Ok(());
    }
    let mut seen = agents::seen(&shared.store.db(), &agent.id)?;
    let pending = agents::unreverted(&shared.store.db(), &agent.id)?;
    if at_rest(&shared.store, &shared.agents, &agent.id, thread.id())?.is_some() {
        seen.routines = besides_open(&seen.routines, &now.routines, &pending)?;
    }
    seen.routines.retain(|task| {
        !agents::expired(task, crate::store::now_ms())
            || now.routines.iter().any(|now| now["id"] == task["id"])
    });
    let routine = turn.is_none() || unreviewed_run(shared, agent, thread)?;
    let mut review = review(agent, &seen, &now, &pending, routine, turn)?;
    let ceiling = thread
        .permissions()
        .map(|held| held.min(agent.permissions))
        .ok_or("Unknown thread permissions.");
    let mut failures = Vec::new();
    let mut held = Vec::new();
    let mut open = Vec::new();
    if !review.held.is_empty() {
        cap(&mut review.held, &pending, ceiling?)?;
        let taken = persist(shared, agent, &mut review.held);
        if let Err(error) = taken {
            announce(shared);
            return Err(error);
        }
        let mut order: Vec<_> = review.held.iter().rev().collect();
        order.sort_by_key(|pending| pending.change.0 != AgentChangeKind::Instructions);
        for pending in order {
            let (kind, mut target, after) = undoing(pending);
            let id = pending.recorded.ok_or("Missing record.")?;
            if kind != AgentChangeKind::Name
                && let Err(error) =
                    restore(shared, agent, Some(thread), id, kind, &after, &mut target).await
            {
                failures.push(format!("Change {id}: {error}"));
                if kind != AgentChangeKind::Instructions {
                    open.push(pending.clone());
                    continue;
                }
            }
            held.push((kind, target, after));
        }
    }
    if failures.len() > open.len() {
        announce(shared);
        return Err(failures.join(" "));
    }
    let mut beside = Vec::new();
    for change in review.beside {
        if pending_for(&open, &change)?.is_none() {
            beside.push(change);
        }
    }
    let kept: Vec<_> = review.kept.into_iter().chain(beside).collect();
    let changed = !held.is_empty() || !kept.is_empty() || !open.is_empty();
    for change in kept {
        if let (AgentChangeKind::Name, Some(name)) = (change.0, &change.2) {
            if agents::rename(&shared.store.db(), &agent.id, name).is_err() {
                continue;
            }
            thread.set_title(name).await?;
        }
        agents::record(
            &shared.store.db(),
            &agent.id,
            thread.id(),
            turn,
            false,
            change,
        )?;
    }
    if changed {
        announce(shared);
    }
    let mut now = baseline(now, &held);
    now.routines = besides_open(&seen.routines, &now.routines, &open)?;
    let mut db = shared.store.db();
    let tx = db.transaction().map_err(failed)?;
    agents::set_seen(&tx, &agent.id, &now)?;
    agents::note(&tx, &agent.id, thread.id(), turn)?;
    agents::set_unreverted(&tx, &agent.id, &open)?;
    tx.commit().map_err(failed)?;
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join(" "))
    }
}

fn baseline(mut now: Snapshot, held: &[Found]) -> Snapshot {
    let task = |text: &Option<String>| routine_json(text).ok().flatten();
    for (kind, before, after) in held {
        match kind {
            AgentChangeKind::Name => {}
            AgentChangeKind::Instructions => {
                now.instructions = before.clone().unwrap_or_default();
            }
            AgentChangeKind::RoutineAdded
            | AgentChangeKind::RoutineRemoved
            | AgentChangeKind::RoutineChanged => {
                let (before, after) = (task(before), task(after));
                now.routines.retain(|task| {
                    after.as_ref().is_none_or(|after| task["id"] != after["id"])
                        && before
                            .as_ref()
                            .is_none_or(|before| task["id"] != before["id"])
                });
                now.routines.extend(before);
            }
        }
    }
    now
}

async fn snapshot(agent: &Agent, thread: &Thread) -> Result<Snapshot, String> {
    Ok(Snapshot {
        instructions: agents::instructions(agent)?,
        routines: routines_of(thread).await?,
    })
}

pub(super) fn last_turn(thread: &Thread) -> Option<u64> {
    thread
        .known_turns()
        .iter()
        .filter(|turn| !matches!(turn.status, TurnStatus::Queued | TurnStatus::Running))
        .map(|turn| turn.number)
        .max()
}
