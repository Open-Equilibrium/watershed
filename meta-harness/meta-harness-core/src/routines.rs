use rusqlite::{Connection, params};
use serde_json::Value;

use crate::agents::routine_identity;
use crate::database::Database;

pub(crate) const SCHEMA: &str = "
CREATE TABLE routine (
    id TEXT NOT NULL, created TEXT NOT NULL DEFAULT '', origin TEXT NOT NULL,
    manager TEXT NOT NULL DEFAULT 'host', agent TEXT, state TEXT NOT NULL,
    thread TEXT, instance TEXT, digest TEXT, PRIMARY KEY (id, created));
";

const UNKNOWN: &str = "Invalid Automation identity.";

#[derive(Default)]
struct Known {
    state: String,
    liquid: bool,
    moved_with: Option<String>,
}

impl Known {
    fn here(&self) -> bool {
        ["here", "waits"].contains(&&*self.state)
    }
}

fn known(db: &Connection, task: &Value) -> Result<Known, String> {
    let known = db.found(
        "SELECT state, manager = 'liquid', iif(origin = 'move', agent, NULL)
         FROM routine WHERE id = ?1 AND created = ?2",
        routine_identity(task).unwrap_or_default(),
        |row| {
            Ok(Known {
                state: row.get(0)?,
                liquid: row.get(1)?,
                moved_with: row.get(2)?,
            })
        },
    )?;
    Ok(known.unwrap_or_default())
}

pub(crate) fn is_here(db: &Connection, task: &Value) -> Result<bool, String> {
    Ok(known(db, task)?.here())
}

pub(crate) fn is_liquids(db: &Connection, task: &Value) -> Result<bool, String> {
    let known = known(db, task)?;
    Ok(known.liquid && known.here())
}

pub(crate) fn is_or_was_liquids(db: &Connection, task: &Value) -> Result<bool, String> {
    let known = known(db, task)?;
    Ok(known.liquid && (known.here() || known.state == "former"))
}

pub(crate) fn ever_liquids(db: &Connection, task: &Value) -> Result<bool, String> {
    let known = known(db, task)?;
    Ok(known.liquid || known.moved_with.is_some() && known.state == "moved")
}

pub(crate) fn has_arrived(db: &Connection, agent: &str, task: &Value) -> Result<bool, String> {
    let known = known(db, task)?;
    Ok(known.here() && known.moved_with.as_deref() == Some(agent))
}

pub(crate) fn waits(db: &Connection, task: &Value) -> Result<bool, String> {
    Ok(known(db, task)?.state == "waits")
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
    let known = known(db, task)?;
    let returns = known.state == "waits" && known.moved_with.as_deref() == Some(agent);
    Ok(known.here() && (known.liquid || !scoped || returns))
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
