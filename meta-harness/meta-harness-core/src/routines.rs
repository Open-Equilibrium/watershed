use rusqlite::{Connection, params};
use serde_json::Value;

use crate::agents::routine_identity;
use crate::database::Database;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS routine (
    id TEXT NOT NULL, created TEXT NOT NULL DEFAULT '', origin TEXT NOT NULL,
    manager TEXT NOT NULL DEFAULT 'host', agent TEXT, state TEXT NOT NULL,
    thread TEXT, instance TEXT, digest TEXT, PRIMARY KEY (id, created));
";

const UNKNOWN: &str = "Invalid routine identity.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Manager {
    Liquid,
    Host,
}

pub(crate) fn manager(db: &Connection, task: &Value) -> Result<Option<Manager>, String> {
    let liquid = db.found(
        "SELECT manager = 'liquid' FROM routine
         WHERE id = ?1 AND created = ?2 AND state IN ('here', 'waits')",
        routine_identity(task).unwrap_or_default(),
        |row| row.get(0),
    )?;
    Ok(liquid.map(|liquid| match liquid {
        true => Manager::Liquid,
        false => Manager::Host,
    }))
}

pub(crate) fn is_liquids(db: &Connection, task: &Value) -> Result<bool, String> {
    Ok(manager(db, task)? == Some(Manager::Liquid))
}

pub(crate) fn is_or_was_liquids(db: &Connection, task: &Value) -> Result<bool, String> {
    db.one(
        "SELECT EXISTS (SELECT 1 FROM routine WHERE id = ?1 AND created = ?2
                        AND manager = 'liquid' AND state IN ('here', 'waits', 'former'))",
        routine_identity(task).unwrap_or_default(),
        |row| row.get(0),
    )
}

pub(crate) fn has_arrived(db: &Connection, agent: &str, task: &Value) -> Result<bool, String> {
    let (id, created) = routine_identity(task).unwrap_or_default();
    db.one(
        "SELECT EXISTS (SELECT 1 FROM routine WHERE id = ?1 AND created = ?2 AND agent = ?3
                        AND origin = 'move' AND state IN ('here', 'waits'))",
        [id, created, agent],
        |row| row.get(0),
    )
}

pub(crate) fn waits(db: &Connection, task: &Value) -> Result<bool, String> {
    db.one(
        "SELECT EXISTS (SELECT 1 FROM routine
                        WHERE id = ?1 AND created = ?2 AND state = 'waits')",
        routine_identity(task).unwrap_or_default(),
        |row| row.get(0),
    )
}

pub(crate) fn before_move(db: &Connection, task: &Value) -> Result<Value, String> {
    let mut before = task.clone();
    if waits(db, task)? {
        before["enabled"] = Value::Bool(true);
    }
    Ok(before)
}

pub(crate) fn made(db: &Connection, task: &Value) -> Result<(), String> {
    db.run(
        "INSERT OR IGNORE INTO routine (id, created, origin, state) VALUES (?1, ?2, 'made', 'here')",
        routine_identity(task).ok_or(UNKNOWN)?,
    )
}

pub(crate) fn goes_along(
    db: &Connection,
    agent: &str,
    task: &Value,
    scoped: bool,
) -> Result<bool, String> {
    Ok(match manager(db, task)? {
        Some(Manager::Liquid) => true,
        Some(Manager::Host) => !scoped || waits(db, task)? && has_arrived(db, agent, task)?,
        None => false,
    })
}

pub(crate) fn give_to_liquid(db: &Connection, identity: (&str, &str)) -> Result<(), String> {
    db.run(
        "UPDATE routine SET state = 'former' WHERE id = ?1 AND created <> ?2
         AND manager = 'liquid' AND state IN ('here', 'waits')",
        identity,
    )?;
    db.run(
        "INSERT INTO routine (id, created, origin, manager, state)
         VALUES (?1, ?2, 'made', 'liquid', 'here')
         ON CONFLICT DO UPDATE SET manager = 'liquid', state = iif(state = 'waits', state, 'here')",
        identity,
    )
}

pub(crate) fn arrived(
    db: &Connection,
    agent: &str,
    task: &Value,
    waits: bool,
) -> Result<(), String> {
    let (id, created) = routine_identity(task).ok_or(UNKNOWN)?;
    db.run(
        "INSERT OR REPLACE INTO routine (id, created, origin, agent, state)
         VALUES (?1, ?2, 'move', ?3, iif(?4, 'waits', 'here'))",
        params![id, created, agent, waits],
    )
}

pub(crate) fn pause(db: &Connection, task: &Value) -> Result<(), String> {
    let paused = db.changed(
        "UPDATE routine SET state = 'waits'
         WHERE id = ?1 AND created = ?2 AND state IN ('here', 'waits')",
        routine_identity(task).ok_or(UNKNOWN)?,
    )?;
    if paused == 1 {
        Ok(())
    } else {
        Err(UNKNOWN.into())
    }
}

pub(crate) fn decided(db: &Connection, identity: (&str, &str)) -> Result<(), String> {
    db.run(
        "UPDATE routine SET state = 'here' WHERE id = ?1 AND created = ?2 AND state = 'waits'",
        identity,
    )
}

pub(crate) fn replaced(db: &Connection, from: &Value, to: &Value) -> Result<(), String> {
    let identities = routine_identity(from).zip(routine_identity(to));
    let ((id, created), (again, since)) = identities.ok_or(UNKNOWN)?;
    db.run(
        "INSERT OR REPLACE INTO routine
         SELECT ?3, ?4, origin, iif(state = 'former', 'host', manager), agent,
                iif(state = 'former', 'here', state), thread, instance, digest
         FROM routine WHERE id = ?1 AND created = ?2",
        [id, created, again, since],
    )?;
    db.run(
        "UPDATE routine SET state = 'former'
         WHERE id = ?1 AND created = ?2 AND state IN ('here', 'waits')",
        [id, created],
    )
}

pub(crate) fn moved(db: &Connection, carried: &[Value]) -> Result<(), String> {
    for identity in carried.iter().filter_map(routine_identity) {
        db.run(
            "UPDATE routine SET state = iif(created = ?2, 'moved', 'untraced')
             WHERE id = ?1 AND state IN ('here', 'waits', 'sent') AND created IN ('', ?2)",
            identity,
        )?;
    }
    Ok(())
}
