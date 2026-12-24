use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::handoff::Handoff;
use crate::store::failed;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS thread_move (
    thread TEXT PRIMARY KEY, handoff TEXT NOT NULL, environment TEXT NOT NULL,
    label TEXT NOT NULL, arrived_as TEXT NOT NULL, state TEXT NOT NULL, reason TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS departed_seen (once INTEGER PRIMARY KEY);
";

const COLUMNS: &str = "thread, handoff, environment, label, arrived_as, state, reason";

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Departed {
    pub thread: String,
    pub handoff: String,
    pub environment: String,
    pub label: String,
    pub arrived_as: String,
}

impl Departed {
    pub fn of(thread: &str, handoff: Handoff) -> Option<Self> {
        let Handoff::Departed {
            handoff_id,
            environment_id,
            label,
            thread_id,
        } = handoff
        else {
            return None;
        };
        Some(Self {
            thread: thread.to_owned(),
            handoff: handoff_id,
            environment: environment_id,
            label,
            arrived_as: thread_id,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    Waits,
    Failed,
    Done,
}

impl State {
    fn stored(self) -> &'static str {
        match self {
            Self::Waits => "waits",
            Self::Failed => "failed",
            Self::Done => "done",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Left {
    pub departed: Departed,
    pub state: State,
    pub reason: String,
}

fn read(row: &Row<'_>) -> rusqlite::Result<Left> {
    let state: String = row.get(5)?;
    let states = [State::Waits, State::Failed];
    let known = states.into_iter().find(|known| known.stored() == state);
    Ok(Left {
        departed: Departed {
            thread: row.get(0)?,
            handoff: row.get(1)?,
            environment: row.get(2)?,
            label: row.get(3)?,
            arrived_as: row.get(4)?,
        },
        state: known.unwrap_or(State::Done),
        reason: row.get(6)?,
    })
}

pub(crate) fn first_look(db: &Connection) -> Result<bool, String> {
    db.execute("INSERT OR IGNORE INTO departed_seen (once) VALUES (1)", [])
        .map_err(failed)
        .map(|noted| noted == 1)
}

pub(crate) fn note(db: &Connection, departed: &Departed, state: State) -> Result<(), String> {
    db.execute(
        &format!(
            "INSERT OR REPLACE INTO thread_move ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, '')"
        ),
        params![
            departed.thread,
            departed.handoff,
            departed.environment,
            departed.label,
            departed.arrived_as,
            state.stored()
        ],
    )
    .map_err(failed)
    .map(|_| ())
}

pub(crate) fn tell(
    db: &Connection,
    thread: &str,
    state: State,
    reason: &str,
) -> Result<(), String> {
    db.execute(
        "UPDATE thread_move SET state = ?2, reason = ?3 WHERE thread = ?1",
        params![thread, state.stored(), reason],
    )
    .map_err(failed)
    .map(|_| ())
}

pub(crate) fn forget(db: &Connection, thread: &str) -> Result<(), String> {
    db.execute("DELETE FROM thread_move WHERE thread = ?1", [thread])
        .map_err(failed)
        .map(|_| ())
}

pub(crate) fn noted(db: &Connection, thread: &str) -> Result<Option<Left>, String> {
    let sql = format!("SELECT {COLUMNS} FROM thread_move WHERE thread = ?1");
    db.query_row(&sql, [thread], read)
        .optional()
        .map_err(failed)
}

pub(crate) fn unfinished(db: &Connection, thread: &str) -> Result<Option<Left>, String> {
    Ok(noted(db, thread)?.filter(|left| left.state != State::Done))
}

pub(crate) fn failed_move(db: &Connection, thread: &str) -> Result<Option<String>, String> {
    let failed = noted(db, thread)?.filter(|left| left.state == State::Failed);
    Ok(failed.map(|left| left.departed.handoff))
}

pub(crate) fn all(db: &Connection) -> Result<Vec<Left>, String> {
    let sql = format!("SELECT {COLUMNS} FROM thread_move WHERE state != 'done' ORDER BY thread");
    let mut query = db.prepare(&sql).map_err(failed)?;
    let rows = query.query_map([], read).map_err(failed)?;
    rows.map(|row| row.map_err(failed)).collect()
}
