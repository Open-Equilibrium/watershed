use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::agents::{self, AgentChangeKind, CarriedFile, Mark, NewAgent, Snapshot};
use crate::store::failed;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS agent_arrival (
    agent TEXT PRIMARY KEY, thread TEXT NOT NULL UNIQUE, memory TEXT NOT NULL DEFAULT '[]');
CREATE TABLE IF NOT EXISTS agent_arrival_routine (
    agent TEXT NOT NULL, routine TEXT NOT NULL, written TEXT NOT NULL, settled INTEGER NOT NULL,
    PRIMARY KEY (agent, routine));
CREATE TABLE IF NOT EXISTS agent_arrived (thread TEXT PRIMARY KEY, handoff TEXT NOT NULL);
";

pub(crate) const MAX_ARRIVED: i64 = 1000;

pub(crate) type Change = (AgentChangeKind, Option<String>, Option<String>);

pub(crate) struct Arrival<'a> {
    pub id: &'a str,
    pub thread: &'a str,
    pub new: &'a NewAgent,
    pub title: &'a str,
    pub icon: &'a str,
    pub set: Option<&'a str>,
    pub handoff: &'a str,
    pub seen: &'a Snapshot,
    pub changes: Vec<Change>,
}

pub(crate) struct RoutineCopy {
    pub id: String,
    pub written: Value,
    pub settled: bool,
}

pub(crate) fn begin(db: &Connection, thread: &str) -> Result<String, String> {
    db.execute(
        "INSERT OR IGNORE INTO agent_arrival (agent, thread) VALUES (?1, ?2)",
        [&crate::t3::fresh_id("agent"), thread],
    )
    .map_err(failed)?;
    let sql = "SELECT agent FROM agent_arrival WHERE thread = ?1";
    db.query_row(sql, [thread], |row| row.get(0))
        .map_err(failed)
}

pub(crate) fn finish(db: &mut Connection, arrival: Arrival) -> Result<(), String> {
    let id = arrival.id;
    let tx = db.transaction().map_err(failed)?;
    let instructions = &arrival.seen.instructions;
    agents::insert(&tx, id, arrival.new, arrival.thread, instructions)?;
    if !arrival.title.is_empty() {
        agents::rename(&tx, id, arrival.title)?;
    }
    agents::set_icon(&tx, id, arrival.icon)?;
    agents::set_tools(&tx, id, arrival.set)?;
    agents::set_seen(&tx, id, arrival.seen)?;
    agents::set_mark(&tx, id, Mark::Carried, Some(arrival.handoff))?;
    for change in arrival.changes {
        agents::record(&tx, id, arrival.thread, None, false, change)?;
    }
    tx.execute("DELETE FROM agent_arrival_routine WHERE agent = ?1", [id])
        .map_err(failed)?;
    crate::thread_sets::keep_copy(&tx, arrival.thread)?;
    tx.commit().map_err(failed)
}

pub(crate) fn open(db: &Connection, id: &str) -> Result<bool, String> {
    let sql = "SELECT EXISTS (SELECT 1 FROM agent_arrival WHERE agent = ?1)";
    db.query_row(sql, [id], |row| row.get(0)).map_err(failed)
}

pub(crate) fn end(db: &Connection, id: &str) -> Result<(), String> {
    db.execute("DELETE FROM agent_arrival WHERE agent = ?1", [id])
        .map_err(failed)
        .map(|_| ())
}

pub(crate) fn acknowledged(db: &Connection, thread: &str, handoff: &str) -> Result<bool, String> {
    let sql = "SELECT EXISTS (SELECT 1 FROM agent_profile p JOIN agent_thread t ON t.agent = p.id
               WHERE t.thread = ?1 AND p.carried = ?2 AND ?2 <> '')
               OR EXISTS (SELECT 1 FROM agent_arrived WHERE thread = ?1 AND handoff = ?2)";
    db.query_row(sql, [thread, handoff], |row| row.get(0))
        .map_err(failed)
}

pub(crate) fn remember(db: &Connection, id: &str) -> Result<(), String> {
    db.execute(
        "INSERT OR REPLACE INTO agent_arrived (thread, handoff)
         SELECT t.thread, p.carried FROM agent_profile p JOIN agent_thread t ON t.agent = p.id
         WHERE p.id = ?1 AND t.generation = 0 AND p.carried <> ''",
        [id],
    )
    .map_err(failed)?;
    db.execute(
        "DELETE FROM agent_arrived WHERE rowid NOT IN
         (SELECT rowid FROM agent_arrived ORDER BY rowid DESC LIMIT ?1)",
        [MAX_ARRIVED],
    )
    .map_err(failed)
    .map(|_| ())
}

pub(crate) fn may_be_forgotten(db: &Connection, thread: &str) -> Result<bool, String> {
    let sql = "SELECT EXISTS (SELECT 1 FROM agent_thread WHERE thread = ?1)
               OR EXISTS (SELECT 1 FROM agent_arrived WHERE thread = ?1)
               OR (SELECT count(*) FROM agent_arrived) >= ?2";
    db.query_row(sql, params![thread, MAX_ARRIVED], |row| row.get(0))
        .map_err(failed)
}

pub(crate) fn unfinished(db: &Connection, thread: &str) -> Result<Option<String>, String> {
    let sql = "SELECT agent FROM agent_arrival WHERE thread = ?1";
    db.query_row(sql, [thread], |row| row.get(0))
        .optional()
        .map_err(failed)
}

pub(crate) fn routine_id(agent: &str, index: usize, task: &Value) -> String {
    let index = index.to_string();
    let source = task["id"].as_str().unwrap_or(&index);
    let digest = crate::hosts::digest(&format!("{agent}\n{source}"));
    format!("scheduled-task:{digest}")
}

pub(crate) fn as_written(task: &Value) -> Value {
    let mut written = agents::routine_copy(task);
    for key in ["threadId", "threadMode", "gateScript"] {
        written[key] = task[key].clone();
    }
    if written["sendMode"].is_null() {
        written["sendMode"] = json!("queue");
    }
    written
}

pub(crate) fn unchanged(task: &Value, written: &Value) -> bool {
    let mut written = written.clone();
    written["projectId"] = task["projectId"].clone();
    *task == written
}

pub(crate) fn used_up(copy: &RoutineCopy, routine: &Value, now_ms: u64) -> bool {
    copy.id == routine["id"] && copy.written["schedule"] == routine["schedule"] && ran(copy, now_ms)
}

pub(crate) fn ran(copy: &RoutineCopy, now_ms: u64) -> bool {
    let schedule = &copy.written["schedule"];
    let run_at = schedule["runAt"].as_str();
    let run_at = run_at.and_then(crate::util::rfc3339_millis);
    copy.settled
        && copy.written["enabled"] == true
        && schedule["type"] == "once"
        && run_at.is_some_and(|run_at| run_at <= crate::store::sql(now_ms))
}

pub(crate) fn routines(db: &Connection, agent: &str) -> Result<Vec<RoutineCopy>, String> {
    let sql = "SELECT routine, written, settled FROM agent_arrival_routine WHERE agent = ?1";
    let mut query = db.prepare(sql).map_err(failed)?;
    let rows = query
        .query_map([agent], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(failed)?;
    rows.map(|row| {
        let (id, written, settled): (String, String, bool) = row.map_err(failed)?;
        let written = serde_json::from_str(&written).map_err(|e| e.to_string())?;
        Ok(RoutineCopy {
            id,
            written,
            settled,
        })
    })
    .collect()
}

pub(crate) fn begin_routine(db: &Connection, agent: &str, written: &Value) -> Result<(), String> {
    db.execute(
        "INSERT OR REPLACE INTO agent_arrival_routine (agent, routine, written, settled)
         VALUES (?1, ?2, ?3, 0)",
        params![agent, written["id"].as_str(), written.to_string()],
    )
    .map_err(failed)
    .map(|_| ())
}

pub(crate) fn settle_routine(db: &Connection, agent: &str, written: &Value) -> Result<(), String> {
    db.execute(
        "UPDATE agent_arrival_routine SET written = ?3, settled = 1
         WHERE agent = ?1 AND routine = ?2",
        params![agent, written["id"].as_str(), written.to_string()],
    )
    .map_err(failed)
    .map(|_| ())
}

pub(crate) fn forget_routine(db: &Connection, agent: &str, routine: &str) -> Result<(), String> {
    db.execute(
        "DELETE FROM agent_arrival_routine WHERE agent = ?1 AND routine = ?2",
        [agent, routine],
    )
    .map_err(failed)
    .map(|_| ())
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
    agents::remove_memory(&folder)
}

fn set_memory(db: &Connection, id: &str, known: &[&String]) -> Result<(), String> {
    db.execute(
        "UPDATE agent_arrival SET memory = ?2 WHERE agent = ?1",
        params![id, json!(known).to_string()],
    )
    .map_err(failed)
    .map(|_| ())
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
    let known: String = db.query_row(sql, [id], |row| row.get(0)).map_err(failed)?;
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
