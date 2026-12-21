use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::agents::{self, Agent};
use crate::config::json;
use crate::store::failed;
use crate::{Blocks, InstructionOrigin, InstructionSource};

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS thread_start (
    thread TEXT PRIMARY KEY, folder TEXT NOT NULL, instructions TEXT NOT NULL);
";

const PROJECT_FILES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    origin: InstructionOrigin,
    name: String,
    digest: String,
}

pub(crate) fn find(blocks: &Blocks, folder: &Path, agent: Option<&Agent>) -> Vec<Found> {
    let found = |origin, name: &str, text: &str| Found {
        origin,
        name: name.to_owned(),
        digest: crate::hosts::digest(text),
    };
    let every = blocks.instructions.iter();
    let every = every.map(|(name, text)| found(InstructionOrigin::EveryAgent, name, text));
    let project = PROJECT_FILES.iter().filter_map(|name| {
        let text = std::fs::read_to_string(folder.join(name)).ok()?;
        Some(found(InstructionOrigin::Project, name, &text))
    });
    let own = agent.and_then(|agent| {
        let text = agents::instructions(agent).ok()?;
        Some(found(InstructionOrigin::Agent, agents::INSTRUCTIONS, &text))
    });
    every.chain(project).chain(own).collect()
}

pub(crate) fn record(
    db: &Connection,
    thread: &str,
    folder: &str,
    found: &[Found],
) -> Result<(), String> {
    db.execute(
        "INSERT OR REPLACE INTO thread_start (thread, folder, instructions) VALUES (?1, ?2, ?3)",
        params![thread, folder, json(&found)],
    )
    .map_err(failed)
    .map(|_| ())
}

pub(crate) fn since_start(
    db: &Connection,
    thread: &str,
    folder: &str,
    found: Vec<Found>,
) -> Result<Vec<InstructionSource>, String> {
    let sql = "SELECT instructions FROM thread_start WHERE thread = ?1 AND folder = ?2";
    let start: Option<String> = db
        .query_row(sql, [thread, folder], |row| row.get(0))
        .optional()
        .map_err(failed)?;
    if start.is_none() {
        record(db, thread, folder, &found)?;
    }
    let start: Option<Vec<Found>> = start
        .map(|start| serde_json::from_str(&start).map_err(|e| e.to_string()))
        .transpose()?;
    let changed = |now: &Found| start.as_ref().is_some_and(|start| !start.contains(now));
    let sources = found.into_iter().map(|now| InstructionSource {
        changed: changed(&now),
        origin: now.origin,
        name: now.name,
    });
    Ok(sources.collect())
}

pub(crate) fn forget(db: &Connection, thread: &str) -> Result<(), String> {
    db.execute("DELETE FROM thread_start WHERE thread = ?1", [thread])
        .map_err(failed)
        .map(|_| ())
}
