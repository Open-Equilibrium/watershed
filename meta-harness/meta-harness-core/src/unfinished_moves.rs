use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::store::failed;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS unfinished_move (
    thread TEXT PRIMARY KEY, handoff TEXT NOT NULL, reason TEXT NOT NULL);
";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct UnfinishedMove {
    pub thread: String,
    pub environment: String,
    pub label: String,
    pub arrived_as: String,
    pub agent: Option<String>,
    pub limited: bool,
    pub reason: String,
    pub trying: bool,
}

pub(crate) fn note(
    db: &Connection,
    thread: &str,
    handoff: &str,
    reason: &str,
) -> Result<(), String> {
    db.execute(
        "INSERT OR REPLACE INTO unfinished_move (thread, handoff, reason) VALUES (?1, ?2, ?3)",
        params![thread, handoff, reason],
    )
    .map_err(failed)
    .map(|_| ())
}

pub(crate) fn forget(db: &Connection, thread: &str) -> Result<(), String> {
    db.execute("DELETE FROM unfinished_move WHERE thread = ?1", [thread])
        .map_err(failed)
        .map(|_| ())
}

pub(crate) fn forget_removed(db: &Connection, thread: &str) -> Result<(), String> {
    db.execute(
        "DELETE FROM unfinished_move
         WHERE thread = ?1 AND thread NOT IN (SELECT thread FROM agent_profile)",
        [thread],
    )
    .map_err(failed)
    .map(|_| ())
}

pub(crate) fn handoff_of(db: &Connection, thread: &str) -> Result<Option<String>, String> {
    let sql = "SELECT handoff FROM unfinished_move WHERE thread = ?1";
    db.query_row(sql, [thread], |row| row.get(0))
        .optional()
        .map_err(failed)
}

pub(crate) fn all(db: &Connection) -> Result<BTreeMap<String, (String, String)>, String> {
    let mut query = db
        .prepare("SELECT thread, handoff, reason FROM unfinished_move")
        .map_err(failed)?;
    let rows = query
        .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))
        .map_err(failed)?;
    rows.map(|row| row.map_err(failed)).collect()
}
