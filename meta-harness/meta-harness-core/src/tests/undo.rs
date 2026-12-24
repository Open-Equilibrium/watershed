use std::path::Path;

use rusqlite::Connection;

use crate::service::undo::began;

const TABLE: &str = "CREATE TABLE orchestration_v2_effect_outbox (
    effect_id TEXT PRIMARY KEY, status TEXT, attempt_count INTEGER NOT NULL, lease_owner TEXT);
    INSERT INTO orchestration_v2_effect_outbox VALUES
        ('waits', 'pending', 0, NULL), ('ran', 'succeeded', 1, 'old');";

fn write(folder: &Path, sql: &str) {
    std::fs::create_dir_all(folder).unwrap();
    let db = Connection::open(folder.join("statev2.sqlite")).unwrap();
    db.pragma_update(None, "journal_mode", "wal").unwrap();
    db.execute_batch(sql).unwrap();
}

fn after(change: &str) -> Result<bool, String> {
    let home = super::Dir::new();
    let copies = home.join("before-update");
    write(&copies, TABLE);
    write(&home, &format!("{TABLE}{change}"));
    began(&home, &copies)
}

#[test]
fn effects_t3_only_recovered_have_not_begun() {
    assert_eq!(after(""), Ok(false));
    let recovered =
        "UPDATE orchestration_v2_effect_outbox SET status = 'cancelled', lease_owner = NULL;
        INSERT INTO orchestration_v2_effect_outbox VALUES ('new', 'pending', 0, NULL);";
    assert_eq!(after(recovered), Ok(false));
}

#[test]
fn a_claimed_effect_has_begun() {
    for claimed in [
        "UPDATE orchestration_v2_effect_outbox
            SET status = 'succeeded', attempt_count = 1 WHERE effect_id = 'waits'",
        "UPDATE orchestration_v2_effect_outbox
            SET status = 'running', attempt_count = 1, lease_owner = 'new' WHERE effect_id = 'waits'",
        "INSERT INTO orchestration_v2_effect_outbox VALUES ('new', 'succeeded', 1, NULL)",
        "UPDATE orchestration_v2_effect_outbox
            SET attempt_count = 0, lease_owner = 'new' WHERE effect_id = 'ran'",
    ] {
        assert_eq!(after(claimed), Ok(true), "{claimed}");
    }
}

#[test]
fn a_claim_that_is_only_in_the_log_has_begun() {
    let home = super::Dir::new();
    let copies = home.join("before-update");
    write(&copies, TABLE);
    write(&home, TABLE);
    assert_eq!(began(&home, &copies), Ok(false));
    let live = Connection::open(home.join("statev2.sqlite")).unwrap();
    live.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    let before = std::fs::read(home.join("statev2.sqlite")).unwrap();
    live.execute_batch(
        "UPDATE orchestration_v2_effect_outbox SET lease_owner = 'new' WHERE effect_id = 'waits'",
    )
    .unwrap();
    assert_eq!(began(&home, &copies), Ok(true));
    assert_eq!(std::fs::read(home.join("statev2.sqlite")).unwrap(), before);
}

#[test]
fn databases_that_cannot_be_compared_are_no_reason_to_go_back() {
    assert!(after("DROP TABLE orchestration_v2_effect_outbox").is_err());
    let home = super::Dir::new();
    write(&home, TABLE);
    assert!(began(&home, &home.join("before-update")).is_err());
    assert!(!home.join("before-update").exists());
}
