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

#[cfg(unix)]
#[tokio::test]
async fn a_successful_migration_must_leave_the_pinned_database_before_preparation() {
    use crate::{Service, ServiceConfig, Trial};

    for retained in [true, false] {
        let home = super::Dir::new();
        if retained {
            write(
                &home.join("t3/userdata"),
                "CREATE TABLE effect_sql_migrations (migration_id INTEGER, name TEXT);
                 INSERT INTO effect_sql_migrations VALUES (1, 'unknown');",
            );
        }
        let t3 = home.join("t3-command");
        super::executable(
            &t3,
            &format!(
                "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 't3 v{}'; exit 0; fi\ntouch \"$T3CODE_HOME/migrated\"\n",
                crate::t3_version()
            ),
        );
        let config = ServiceConfig {
            home: home.to_path_buf(),
            t3,
            relay: Default::default(),
            liq: Default::default(),
            acp_agents: vec![],
        };
        let trial = Trial {
            verify_backup: |_| Ok(()),
            prepared: Box::pin(async { panic!("the launcher must still be able to roll back") }),
            started: Box::new(|| panic!("no work may start")),
        };
        let error = Service::start_on_trial(config, trial).await.err().unwrap();
        assert!(home.join("t3/migrated").exists());
        assert!(error.contains("statev2.sqlite"), "{error}");
    }
}
