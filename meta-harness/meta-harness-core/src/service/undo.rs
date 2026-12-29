use std::fs::File;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};

const TRIES: u32 = 300;
const WAIT: Duration = Duration::from_millis(100);
const DATABASE: &str = "statev2.sqlite";

const BEGUN: &str = "T3 may have gone on with threads.";

pub fn check_databases(home: &Path) -> Result<(), String> {
    retained_meta(home, None).map(drop)
}

pub(super) fn retained_meta(home: &Path, lock: Option<&File>) -> Result<bool, String> {
    let retained = check_database(home, "meta-harness.sqlite", lock, crate::store::compatible)?;
    retained_t3(&home.join("t3"), lock)?;
    Ok(retained)
}

pub(super) fn retained_t3(t3_home: &Path, lock: Option<&File>) -> Result<bool, String> {
    check_database(&t3_home.join("userdata"), DATABASE, lock, |db| {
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
    folder: &Path,
    name: &str,
    lock: Option<&File>,
    matches: impl FnOnce(&Connection) -> rusqlite::Result<bool>,
) -> Result<bool, String> {
    let path = folder.join(name);
    let absent = |file: &Path| matches!(file.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
    if absent(&path)
        && ["-wal", "-shm", "-journal"]
            .iter()
            .all(|suffix| absent(&folder.join(format!("{name}{suffix}"))))
        && absent(&folder.join("before-update").join(name))
        && (name != DATABASE || absent(&folder.join("server-owner.sqlite")))
    {
        return Ok(false);
    }
    let flags = if lock.is_some() && folder.join(format!("{name}-journal")).is_file() {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    if Connection::open_with_flags(&path, flags).and_then(|db| matches(&db)) == Ok(true) {
        return Ok(true);
    }
    Err(format!(
        "Cannot verify {} for Meta-Harness with T3 {}. Keep the existing installation. \
         A database change needs a backup and trial.",
        path.display(),
        crate::t3_version()
    ))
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
