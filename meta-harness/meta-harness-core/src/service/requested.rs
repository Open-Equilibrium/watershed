use crate::util::lock;
use std::time::Instant;

use rusqlite::{Connection, params};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::Shared;
use crate::agents::{self, Agent, RoutineStanding};
use crate::database::{Database, failed};
use crate::t3::FIRST_WAIT;
use crate::t3::answer::each;
use crate::t3::left_behind::{has_ended, running};
use crate::unfinished_moves::{self, State};

const PREPARED: &str = "prepared";
const SENT: &str = "sent";
const CREATED: &str = "created";
const MOVED: &str = "moved";
const UNTRACED: &str = "untraced";
const DECLINED: &str = "declined";
const KEPT: &str = "kept";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Close {
    No,
    IfAbsent,
    AsItIs,
}

struct Requested {
    agent: Option<String>,
    thread: Option<String>,
    instance: Option<String>,
    state: String,
    digest: Option<String>,
    created: Option<String>,
}

fn requested(db: &Connection, id: &str) -> Result<Option<Requested>, String> {
    db.found(
        "SELECT agent, thread, instance, iif(state IN ('here', 'waits', 'former'), 'created', state),
                digest, nullif(created, '')
         FROM routine WHERE id = ?1 AND origin = 'request' ORDER BY rowid DESC LIMIT 1",
        [id],
        |row| {
            Ok(Requested {
                agent: row.get(0)?,
                thread: row.get(1)?,
                instance: row.get(2)?,
                state: row.get(3)?,
                digest: row.get(4)?,
                created: row.get(5)?,
            })
        },
    )
}

fn digest(task: &Value) -> String {
    let settings = (agents::routine_copy(task), &task["threadMode"]);
    crate::util::hex(&Sha256::digest(serde_json::json!(settings).to_string()))
}

pub(super) const NO_T3: &str =
    "Meta-Harness could not identify T3's process, so it asked for nothing.";

pub(super) async fn instance(shared: &Shared) -> Result<Option<String>, String> {
    let home = shared.home.join("t3");
    let found = tokio::task::spawn_blocking(move || running(&home));
    found.await.map_err(|error| error.to_string())?
}

fn refusal(standing: RoutineStanding) -> String {
    match standing {
        RoutineStanding::Absent | RoutineStanding::Unrecorded => {
            "This agent host has no record of this request, so it sends nothing."
        }
        RoutineStanding::Withdrawn | RoutineStanding::Kept => {
            "This request for an Automation is closed."
        }
        RoutineStanding::Removed | RoutineStanding::Moved => {
            "This agent host created this Automation already, and it is gone."
        }
        RoutineStanding::Untraced => {
            "T3 may have run or lost this Automation already, so it is not sent again."
        }
        RoutineStanding::Unknown => "T3 did not answer whether it created this Automation.",
        RoutineStanding::Unchanged | RoutineStanding::Changed | RoutineStanding::Unproven => {
            "Another scheduled task has this id."
        }
    }
    .into()
}

pub(super) async fn prepare(shared: &Shared, id: &str) -> Result<(), String> {
    match standing(shared, id, Close::No).await? {
        RoutineStanding::Absent => {}
        RoutineStanding::Unrecorded => shared.store.db().run(
            "INSERT INTO routine (id, origin, state) VALUES (?1, 'request', ?2)",
            [id, PREPARED],
        )?,
        other => return Err(refusal(other)),
    }
    let mut prepared = lock(&shared.agents.prepared);
    prepared.retain(|_, at| in_time(*at));
    prepared.insert(id.to_owned(), Instant::now());
    Ok(())
}

fn in_time(prepared: Instant) -> bool {
    prepared.elapsed() < FIRST_WAIT
}

pub(super) async fn begin(
    shared: &Shared,
    id: &str,
    agent: &str,
    thread: &str,
    prepared: Option<Instant>,
) -> Result<(), String> {
    let known = standing(shared, id, Close::No).await?;
    if known != RoutineStanding::Absent {
        return Err(refusal(known));
    }
    let instance = instance(shared).await?.ok_or(NO_T3)?;
    if !prepared.is_some_and(in_time) {
        return Err("This request reached the agent host too late, so it sends nothing.".into());
    }
    let begun = shared.store.db().changed(
        "UPDATE routine SET agent = ?2, thread = ?3, instance = ?4, state = ?5
         WHERE id = ?1 AND created = '' AND state = ?6",
        params![id, agent, thread, instance, SENT, PREPARED],
    )?;
    match begun {
        1 => Ok(()),
        _ => Err(refusal(RoutineStanding::Unrecorded)),
    }
}

pub(super) fn created(
    db: &Connection,
    id: &str,
    saved: &Value,
    request: &Value,
) -> Result<(), String> {
    let tx = db.unchecked_transaction().map_err(failed)?;
    tx.run(
        "UPDATE routine SET created = ?2, digest = ?3 WHERE id = ?1 AND created = ''",
        params![id, saved["createdAt"].as_str(), digest(saved)],
    )?;
    super::liquid::record(&tx, saved, request)?;
    tx.commit().map_err(failed)
}

fn close(db: &Connection, id: &str, state: &str) -> Result<(), String> {
    db.run(
        "INSERT INTO routine (id, origin, state) VALUES (?1, 'request', ?2)
         ON CONFLICT DO UPDATE SET state = excluded.state",
        [id, state],
    )
}

pub(super) async fn standing(
    shared: &Shared,
    id: &str,
    closes: Close,
) -> Result<RoutineStanding, String> {
    let (known, agent) = recorded(shared, &shared.store.db(), id)?;
    let sent = known.as_ref().filter(|known| known.state == SENT);
    let asked = match sent {
        Some(sent) => ended_since(shared, sent).await?,
        None => None,
    };
    let list = crate::thread::details::checked_task_list(&shared.host.client).await?;
    if known
        .as_ref()
        .is_some_and(|known| missing(&list, id) && is_open(known))
    {
        super::agents::observe_missing(shared, &list, id).await?;
    }
    let reachable = match agent {
        Some(Agent { thread, .. }) => {
            let exists = crate::host::thread_exists(&shared.host.client, &thread).await?;
            exists.then_some(thread)
        }
        None => None,
    };
    let ended = asked.is_some() && asked == instance(shared).await?;
    let db = shared.store.db();
    let (known, agent) = recorded(shared, &db, id)?;
    let cannot_land = ended || known.as_ref().is_none_or(|known| known.state != SENT);
    let switching = agent
        .as_ref()
        .is_some_and(|agent| agent.previous.is_some() || reachable.as_ref() != Some(&agent.thread));
    if known.as_ref().is_some_and(|known| known.state == MOVED) {
        return Ok(RoutineStanding::Moved);
    }
    if let Some(task) = each(&list["tasks"]).find(|task| task["id"] == id) {
        let tried = known.as_ref().is_some_and(|known| known.state != PREPARED);
        let owned = crate::routines::is_liquids(&db, task)?;
        let this = known.as_ref().filter(|known| {
            known.created.is_some() && known.created.as_deref() == task["createdAt"].as_str()
        });
        let digested = this.and_then(|known| known.digest.as_ref());
        let Some(before) = digested.filter(|_| owned) else {
            if closes == Close::AsItIs && !tried {
                close(&db, id, KEPT)?;
            }
            return Ok(RoutineStanding::Unproven);
        };
        let on = task["threadId"].as_str();
        let threads = [
            known.as_ref().and_then(|known| known.thread.as_deref()),
            agent.as_ref().map(|agent| &*agent.thread),
        ];
        return Ok(
            match *before == digest(task) && on.is_some() && threads.contains(&on) {
                true => RoutineStanding::Unchanged,
                false => RoutineStanding::Changed,
            },
        );
    }
    if switching || !cannot_land {
        return Ok(RoutineStanding::Unknown);
    }
    if let Some(known) = known.as_ref()
        && is_open(known)
        && let Some(open) = kept_open(shared, &db, id, known, agent.as_ref())?
    {
        return Ok(open);
    }
    match known.map(|known| known.state).as_deref() {
        Some(CREATED) => Ok(RoutineStanding::Removed),
        Some(DECLINED) => Ok(RoutineStanding::Withdrawn),
        Some(KEPT) => Ok(RoutineStanding::Kept),
        Some(UNTRACED) => Ok(RoutineStanding::Untraced),
        _ if closes == Close::IfAbsent => {
            close(&db, id, DECLINED)?;
            Ok(RoutineStanding::Withdrawn)
        }
        Some(SENT) => Ok(RoutineStanding::Untraced),
        Some(PREPARED) => {
            let prepared = lock(&shared.agents.prepared);
            Ok(match prepared.get(id).is_some_and(|at| in_time(*at)) {
                true => RoutineStanding::Unknown,
                false => RoutineStanding::Absent,
            })
        }
        _ => Ok(RoutineStanding::Unrecorded),
    }
}

fn missing(list: &Value, id: &str) -> bool {
    !each(&list["tasks"]).any(|task| task["id"] == id)
}

fn is_open(known: &Requested) -> bool {
    [CREATED, SENT].contains(&&*known.state)
}

fn kept_open(
    shared: &Shared,
    db: &Connection,
    id: &str,
    known: &Requested,
    asked: Option<&Agent>,
) -> Result<Option<RoutineStanding>, String> {
    let agents = agents::list(db, &shared.home)?;
    let mut carried = None;
    for agent in &agents {
        let sent = agents::sent(db, &agent.id)?;
        if let Some(sent) = sent.filter(|sent| sent.carried.iter().any(|task| task["id"] == id)) {
            if sent.thread == agent.thread {
                return Ok(Some(RoutineStanding::Unknown));
            }
            carried = Some(RoutineStanding::Untraced);
        }
    }
    if carried.is_some() {
        return Ok(carried);
    }
    if let Some(agent) = asked {
        let retried = lock(&shared.agents.retrying).contains(&agent.thread);
        let noted = unfinished_moves::noted(db, &agent.thread)?;
        if retried || noted.is_some_and(|left| left.state == State::Waits) {
            return Ok(Some(RoutineStanding::Unknown));
        }
    }
    let same = |task: &Value| {
        let created = known.created.as_deref();
        task["id"] == id && created.is_none_or(|created| task["createdAt"] == created)
    };
    if shared.agents.packed(same) {
        return Ok(Some(RoutineStanding::Unknown));
    }
    for agent in &agents {
        if super::agents::last_known(shared, db, agent)?
            .iter()
            .any(same)
        {
            return Ok(Some(RoutineStanding::Unknown));
        }
    }
    Ok(None)
}

fn recorded(
    shared: &Shared,
    db: &Connection,
    id: &str,
) -> Result<(Option<Requested>, Option<Agent>), String> {
    let known = requested(db, id)?;
    let agent = match known.as_ref().and_then(|known| known.agent.as_ref()) {
        Some(agent) => agents::get(db, &shared.home, agent)?,
        None => None,
    };
    Ok((known, agent))
}

async fn ended_since(shared: &Shared, sent: &Requested) -> Result<Option<String>, String> {
    let Some(received) = sent.instance.clone() else {
        return Ok(None);
    };
    let ended = tokio::task::spawn_blocking(move || has_ended(&received));
    if !ended.await.map_err(|error| error.to_string())?? {
        return Ok(None);
    }
    instance(shared).await
}
