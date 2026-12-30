use rusqlite::Connection;
use serde_json::{Value, json};

use super::Shared;
use super::agents::{routine_json, routine_mode};
use crate::Permissions;
use crate::agents::{self, Agent, AgentChangeKind, Found, Snapshot, Unreverted};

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
                let approved = routine_json(before)?.ok_or("Missing routine.")?;
                let live = routine_json(after)?.ok_or("Missing routine.")?;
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
        Some(earlier) => routine_json(&earlier.change.1)?.zip(routine_json(&earlier.change.2)?),
        None => None,
    };
    let by_run = |key: &str| {
        run.as_ref()
            .is_some_and(|(before, after)| before[key] != after[key] && after[key] == live[key])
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
        let mut target = routine_json(&change.target)?.ok_or("Missing routine.")?;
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
    let tx = db.transaction().map_err(crate::database::failed)?;
    keep_record(&tx, agent, held)?;
    agents::set_unreverted(&tx, &agent.id, held)?;
    tx.commit().map_err(crate::database::failed)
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
