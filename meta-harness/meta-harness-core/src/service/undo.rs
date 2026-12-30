use std::fs::File;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};

const TRIES: u32 = 300;
const WAIT: Duration = Duration::from_millis(100);
pub(super) const CREATING: &str = "being-created";
const DATABASE: &str = "statev2.sqlite";

const BEGUN: &str = "T3 may have gone on with threads.";

pub fn check_databases(home: &Path) -> Result<(), String> {
    retained_meta(home, None)?;
    retained_t3(home, None).map(drop)
}

pub(super) fn note_creation(home: &Path) -> Result<(), String> {
    let note = home.join(CREATING);
    crate::platform::write_atomic(&note, crate::t3_version().as_bytes(), false)
        .map_err(|e| format!("Could not write {}: {e}", note.display()))
}

pub(super) fn retained_meta(home: &Path, lock: Option<&File>) -> Result<bool, String> {
    check_database(
        home,
        "",
        "meta-harness.sqlite",
        lock,
        crate::store::compatible,
    )
}

pub(super) fn retained_t3(home: &Path, lock: Option<&File>) -> Result<bool, String> {
    check_database(home, "t3/userdata", DATABASE, lock, |db| {
        let mut query = db.prepare(
            "SELECT migration_id, name FROM effect_sql_migrations ORDER BY migration_id",
        )?;
        let mut rows = query.query([])?;
        let mut digest = Sha256::new();
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let name: String = row.get(1)?;
            digest.update(id.to_be_bytes());
            digest.update((name.len() as u64).to_be_bytes());
            digest.update(name.as_bytes());
        }
        Ok(crate::t3_version() == "0.1.18"
            && crate::util::hex(&digest.finalize())
                == "899499ea5977271d669419c08a7302f10f7111d8f3a754235f9654ef5982e3e7")
    })
}

fn check_database(
    home: &Path,
    folder: &str,
    name: &str,
    lock: Option<&File>,
    matches: impl FnOnce(&Connection) -> rusqlite::Result<bool>,
) -> Result<bool, String> {
    let folder = home.join(folder);
    let path = folder.join(name);
    let absent = |file: &Path| matches!(file.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
    let creator = std::fs::read_to_string(home.join(CREATING)).ok();
    let own = creator.as_deref() == Some(crate::t3_version());
    if absent(&path)
        && ["-wal", "-shm", "-journal"]
            .iter()
            .all(|suffix| absent(&folder.join(format!("{name}{suffix}"))))
        && absent(&folder.join("before-update").join(name))
        && (name != DATABASE || own || absent(&folder.join("server-owner.sqlite")))
    {
        return Ok(false);
    }
    let flags = if lock.is_some() && folder.join(format!("{name}-journal")).is_file() {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let open = || Connection::open_with_flags(&path, flags);
    if open().and_then(|db| matches(&db)) == Ok(true) {
        return Ok(true);
    }
    if let Some(creator) = creator {
        if !own {
            return Err(format!(
                "The first start of Meta-Harness with T3 {creator} did not finish creating {}, so \
                 nothing was changed. Start that version once to finish it, or set \
                 META_HARNESS_HOME to a new folder.",
                path.display()
            ));
        }
        let unused = open().and_then(|db| is_unused(&db));
        if unused.unwrap_or(name != DATABASE) {
            return Ok(false);
        }
    }
    Err(format!(
        "This version of Meta-Harness, with T3 {}, cannot open {}. Nothing was changed. Keep using \
         the Meta-Harness you had before; if it is gone, install that version again.",
        crate::t3_version(),
        path.display()
    ))
}

fn is_unused(db: &Connection) -> rusqlite::Result<bool> {
    let mut tables = db.prepare(
        "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
         AND name NOT LIKE 'orchestration_v2_message_%search%'
         AND name NOT IN ('effect_sql_migrations', 'orchestration_v2_projection_metadata')",
    )?;
    let mut tables = tables.query([])?;
    while let Some(row) = tables.next()? {
        let name: String = row.get(0)?;
        let holds_rows = format!("SELECT EXISTS (SELECT 1 FROM \"{name}\")");
        if db.query_row(&holds_rows, [], |row| row.get(0))? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub async fn settle(home: &Path) -> Result<(), String> {
    let alone = alone(home).await?;
    stop_t3(home, alone).await.map(drop)
}

pub async fn undo(home: &Path, copies: &str) -> Result<(), String> {
    let runtime = crate::t3::runtime_file(&home.join("t3"));
    let published = || runtime.try_exists().unwrap_or(true);
    let mut begun = published();
    let alone = alone(home).await?;
    begun |= published();
    let _alone = stop_t3(home, alone).await?;
    begun |= published();
    let data = home.join("t3").join("userdata");
    if begun || began(&data, &data.join(copies))? {
        return Err(BEGUN.to_owned());
    }
    Ok(())
}

async fn alone(home: &Path) -> Result<File, String> {
    let mut tries = 0;
    loop {
        match super::take_lock(home) {
            Err(_) if tries < TRIES => tries += 1,
            taken => return taken,
        }
        tokio::time::sleep(WAIT).await;
    }
}

async fn stop_t3(home: &Path, alone: File) -> Result<File, String> {
    let t3_home = home.join("t3");
    tokio::task::spawn_blocking(move || crate::t3::stop_left_behind(&t3_home).map(|()| alone))
        .await
        .map_err(|e| e.to_string())?
}

pub(crate) fn began(data: &Path, copies: &Path) -> Result<bool, String> {
    let copy = copies.join(DATABASE);
    let copy = copy
        .to_str()
        .ok_or_else(|| format!("{} is not UTF-8.", copy.display()))?;
    let read = || -> rusqlite::Result<bool> {
        let db =
            Connection::open_with_flags(data.join(DATABASE), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.execute("ATTACH ?1 AS copy", [copy])?;
        db.query_row(
            "SELECT EXISTS (
                SELECT 1 FROM main.orchestration_v2_effect_outbox AS live
                LEFT JOIN copy.orchestration_v2_effect_outbox AS old USING (effect_id)
                WHERE live.attempt_count > COALESCE(old.attempt_count, 0)
                   OR live.lease_owner IS NOT NULL AND live.lease_owner IS NOT old.lease_owner)",
            [],
            |row| row.get(0),
        )
    };
    read().map_err(|e| format!("Could not compare T3's databases: {e}"))
}
