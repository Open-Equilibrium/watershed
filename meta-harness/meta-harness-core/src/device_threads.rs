use rusqlite::{Connection, OptionalExtension};

use crate::store::failed;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS device_thread (thread TEXT PRIMARY KEY, client TEXT NOT NULL);
";

pub(crate) fn started(db: &Connection, thread: &str, client: Option<&str>) -> Result<(), String> {
    let Some(client) = client else {
        return forget(db, thread);
    };
    let written = db
        .execute(
            "INSERT INTO device_thread (thread, client) VALUES (?1, ?2) \
             ON CONFLICT (thread) DO UPDATE SET client = client WHERE client = excluded.client",
            [thread, client],
        )
        .map_err(failed)?;
    if written == 0 {
        return Err("Another device started this thread.".to_owned());
    }
    Ok(())
}

pub(crate) fn device(db: &Connection, thread: &str) -> Result<Option<String>, String> {
    db.query_row(
        "SELECT client FROM device_thread WHERE thread = ?1",
        [thread],
        |row| row.get(0),
    )
    .optional()
    .map_err(failed)
}

pub(crate) fn forget(db: &Connection, thread: &str) -> Result<(), String> {
    db.execute("DELETE FROM device_thread WHERE thread = ?1", [thread])
        .map_err(failed)
        .map(|_| ())
}

pub(crate) fn forget_client(db: &Connection, client: &str) -> Result<(), String> {
    db.execute("DELETE FROM device_thread WHERE client = ?1", [client])
        .map_err(failed)
        .map(|_| ())
}
