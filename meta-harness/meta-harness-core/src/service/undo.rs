use std::fs::File;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

const TRIES: u32 = 300;
const WAIT: Duration = Duration::from_millis(100);
const DATABASE: &str = "statev2.sqlite";

const BEGUN: &str = "T3 may have gone on with threads.";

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
