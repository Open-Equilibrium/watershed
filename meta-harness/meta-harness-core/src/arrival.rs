pub(crate) mod transfer;

use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::agents::{self, AgentChangeKind, CarriedChange, CarriedFile, Mark, NewAgent, Snapshot};
use crate::database::{Database, failed};
use crate::routines;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AutomationTransferStatus {
    Pending,
    Succeeded,
    Failed,
    Unconfirmed,
}

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS agent_transfer (
    job TEXT PRIMARY KEY, thread TEXT NOT NULL, handoff TEXT NOT NULL,
    client TEXT NOT NULL, paired INTEGER NOT NULL, access TEXT NOT NULL,
    fingerprint TEXT NOT NULL, payload TEXT, state TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS agent_transfer_pending ON agent_transfer(state) WHERE state='pending';
CREATE INDEX IF NOT EXISTS agent_transfer_thread ON agent_transfer(thread, handoff);
CREATE TABLE IF NOT EXISTS agent_arrival (
    agent TEXT PRIMARY KEY, thread TEXT NOT NULL UNIQUE, memory TEXT NOT NULL DEFAULT '[]',
    routines TEXT NOT NULL DEFAULT '[]');
CREATE TABLE IF NOT EXISTS agent_arrived (thread TEXT PRIMARY KEY, handoff TEXT NOT NULL);
";

pub(crate) const MAX_ARRIVED: i64 = 1000;
pub(crate) const UNCONFIRMED: &str = "T3 did not confirm the routine.";

pub(crate) struct Arrival<'a> {
    pub job: &'a str,
    pub id: &'a str,
    pub thread: &'a str,
    pub new: &'a NewAgent,
    pub title: &'a str,
    pub icon: &'a str,
    pub set: Option<&'a str>,
    pub handoff: &'a str,
    pub instructions: String,
    pub routines: Vec<Value>,
    pub waiting: Vec<CarriedChange>,
}

pub(crate) fn begin(db: &Connection, thread: &str) -> Result<String, String> {
    db.run(
        "INSERT OR IGNORE INTO agent_arrival (agent, thread) VALUES (?1, ?2)",
        [&crate::t3::fresh_id("agent"), thread],
    )?;
    let sql = "SELECT agent FROM agent_arrival WHERE thread = ?1";
    db.one(sql, [thread], |row| row.get(0))
}

pub(crate) fn finish(db: &mut Connection, arrival: Arrival) -> Result<(), String> {
    let id = arrival.id;
    let tx = db.transaction().map_err(failed)?;
    let mut seen = Snapshot {
        instructions: arrival.instructions,
        routines: arrival.routines,
        fresh: false,
    };
    agents::insert(&tx, id, arrival.new, arrival.thread, &seen.instructions)?;
    if !arrival.title.is_empty() {
        agents::rename(&tx, id, arrival.title)?;
    }
    agents::set_icon(&tx, id, arrival.icon)?;
    agents::set_tools(&tx, id, arrival.set)?;
    agents::set_mark(&tx, id, Mark::Carried, Some(arrival.handoff))?;
    for routine in &mut seen.routines {
        routines::arrived(&tx, id, routine, routine["enabled"] == true)?;
        routine["enabled"] = Value::Bool(false);
    }
    agents::set_seen(&tx, id, &seen)?;
    for change in arrival.waiting {
        if change.kind == AgentChangeKind::RoutineAdded
            && let Some(proposed) =
                crate::service::agents::routine_text(change.kind, &change.after)?
            && agents::routine_identity(&proposed).is_some()
        {
            routines::arrived(&tx, id, &proposed, false)?;
        }
        agents::bring(&tx, id, arrival.thread, change)?;
    }
    crate::thread_sets::keep_copy(&tx, arrival.thread)?;
    transfer::finish(&tx, arrival.job, AutomationTransferStatus::Succeeded)?;
    tx.commit().map_err(failed)
}

pub(crate) fn open(db: &Connection, id: &str) -> Result<bool, String> {
    let sql = "SELECT EXISTS (SELECT 1 FROM agent_arrival WHERE agent = ?1)";
    db.one(sql, [id], |row| row.get(0))
}

pub(crate) fn end(db: &Connection, id: &str) -> Result<(), String> {
    db.run("DELETE FROM agent_arrival WHERE agent = ?1", [id])
}

pub(crate) fn acknowledged(db: &Connection, thread: &str, handoff: &str) -> Result<bool, String> {
    let sql = "SELECT EXISTS (SELECT 1 FROM agent_profile p JOIN agent_thread t ON t.agent = p.id
               WHERE t.thread = ?1 AND p.carried = ?2 AND ?2 <> '')
               OR EXISTS (SELECT 1 FROM agent_arrived WHERE thread = ?1 AND handoff = ?2)
               OR EXISTS (SELECT 1 FROM agent_transfer WHERE thread = ?1 AND handoff = ?2
                          AND ?2 <> '' AND state = 'succeeded')";
    db.one(sql, [thread, handoff], |row| row.get(0))
}

pub(crate) fn awaiting_introduction(
    db: &Connection,
    thread: &str,
    handoff: &str,
) -> Result<Option<String>, String> {
    db.found(
        "SELECT a.agent FROM agent_arrival a JOIN agent_profile p ON p.id=a.agent
         WHERE a.thread=?1 AND p.thread=a.thread AND p.carried=?2",
        [thread, handoff],
        |row| row.get(0),
    )
}

pub(crate) fn remember(db: &Connection, id: &str) -> Result<(), String> {
    db.run(
        "INSERT OR REPLACE INTO agent_arrived (thread, handoff)
         SELECT t.thread, p.carried FROM agent_profile p JOIN agent_thread t ON t.agent = p.id
         WHERE p.id = ?1 AND t.generation = 0 AND p.carried <> ''",
        [id],
    )?;
    db.run(
        "DELETE FROM agent_arrived WHERE rowid NOT IN
         (SELECT rowid FROM agent_arrived ORDER BY rowid DESC LIMIT ?1)",
        [MAX_ARRIVED],
    )
}

pub(crate) fn may_be_forgotten(db: &Connection, thread: &str) -> Result<bool, String> {
    let sql = "SELECT EXISTS (SELECT 1 FROM agent_thread WHERE thread = ?1)
               OR EXISTS (SELECT 1 FROM agent_arrived WHERE thread = ?1)
               OR (SELECT count(*) FROM agent_arrived) >= ?2";
    db.one(sql, params![thread, MAX_ARRIVED], |row| row.get(0))
}

pub(crate) fn unfinished(db: &Connection, thread: &str) -> Result<Option<String>, String> {
    let sql = "SELECT agent FROM agent_arrival WHERE thread = ?1";
    db.found(sql, [thread], |row| row.get(0))
}

pub(crate) fn routine_id(agent: &str, index: usize, task: &Value) -> String {
    let index = index.to_string();
    let source = task["id"].as_str().unwrap_or(&index);
    let digest = crate::hosts::digest(&format!("{agent}\n{source}"));
    format!("scheduled-task:{digest}")
}

pub(crate) fn copies(db: &Connection, agent: &str) -> Result<Vec<String>, String> {
    let sql = "SELECT routines FROM agent_arrival WHERE agent = ?1";
    let routines: Option<String> = db.found(sql, [agent], |row| row.get(0))?;
    let routines = routines.as_deref().unwrap_or("[]");
    serde_json::from_str(routines).map_err(|e| e.to_string())
}

pub(crate) fn set_copies(db: &Connection, agent: &str, ids: &[String]) -> Result<(), String> {
    db.run(
        "UPDATE agent_arrival SET routines = ?2 WHERE agent = ?1",
        params![agent, json!(ids).to_string()],
    )
}

pub(crate) fn place_memory(
    store: &crate::store::Store,
    home: &Path,
    id: &str,
    files: &[CarriedFile],
) -> Result<String, String> {
    let folder = agents::memory(home, id);
    let earlier = untouched_memory(&store.db(), &folder, id)?;
    let next = digest(files);
    let known: Vec<_> = earlier.iter().chain([&next]).collect();
    set_memory(&store.db(), id, &known)?;
    agents::unpack(&folder, files, |displaced| {
        known_memory(&store.db(), id, displaced, &folder).map(|_| ())
    })?;
    set_memory(&store.db(), id, &[&next])?;
    agents::instructions_in(&folder)
}

pub(crate) fn discard_memory(
    store: &crate::store::Store,
    home: &Path,
    id: &str,
) -> Result<(), String> {
    let folder = agents::memory(home, id);
    untouched_memory(&store.db(), &folder, id)?;
    #[cfg(any(test, feature = "test-harness"))]
    let paused = crate::harness::removal::before(&folder);
    let result = agents::remove_memory(&folder);
    #[cfg(any(test, feature = "test-harness"))]
    if let Some(done) = paused {
        let _ = done.send(());
    }
    result
}

fn set_memory(db: &Connection, id: &str, known: &[&String]) -> Result<(), String> {
    db.run(
        "UPDATE agent_arrival SET memory = ?2 WHERE agent = ?1",
        params![id, json!(known).to_string()],
    )
}

fn untouched_memory(db: &Connection, folder: &Path, id: &str) -> Result<Option<String>, String> {
    let places: [PathBuf; 2] = [folder.to_path_buf(), folder.with_extension("replaced")];
    match places.iter().find(|place| place.exists()) {
        Some(there) => known_memory(db, id, there, there).map(Some),
        None => Ok(None),
    }
}

fn known_memory(db: &Connection, id: &str, there: &Path, shown: &Path) -> Result<String, String> {
    let found = digest(&agents::carried_files(there)?);
    let sql = "SELECT memory FROM agent_arrival WHERE agent = ?1";
    let known: String = db.one(sql, [id], |row| row.get(0))?;
    let known: Vec<String> = serde_json::from_str(&known).map_err(|e| e.to_string())?;
    if known.contains(&found) {
        Ok(found)
    } else {
        Err(format!(
            "The agent's memory copied by an earlier try was changed on this host. \
             Move {} elsewhere to let the agent arrive.",
            shown.display()
        ))
    }
}

fn digest(files: &[CarriedFile]) -> String {
    let mut files: Vec<_> = files.iter().map(|file| (&file.path, &file.bytes)).collect();
    files.sort();
    crate::hosts::digest(&json!(files).to_string())
}
