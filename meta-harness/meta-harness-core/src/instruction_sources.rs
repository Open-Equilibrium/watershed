use std::io::Read;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::Blocks;
use crate::agents::{self, Agent};
use crate::config::json;
use crate::store::failed;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS thread_start (
    thread TEXT PRIMARY KEY, folder TEXT NOT NULL, instructions TEXT NOT NULL);
";

const PROJECT_FILES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];

const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum InstructionOrigin {
    EveryAgent,
    Project,
    Agent,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct InstructionSource {
    pub origin: InstructionOrigin,
    pub name: String,
    pub changed: bool,
}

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
        let text = plain_text(&folder.join(name))?;
        Some(found(InstructionOrigin::Project, name, &text))
    });
    let own = agent.map(|agent| {
        let text = plain_text(&agents::instructions_file(agent)).unwrap_or_default();
        found(InstructionOrigin::Agent, agents::INSTRUCTIONS, &text)
    });
    every.chain(project).chain(own).collect()
}

fn plain_text(path: &Path) -> Option<String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        rustix::fs::OFlags::NONBLOCK.bits() as i32,
    );
    let file = options.open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    file.take(MAX_BYTES + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= MAX_BYTES).then_some(text)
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
