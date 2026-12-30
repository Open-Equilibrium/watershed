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

#[cfg(unix)]
#[tokio::test]
async fn an_interrupted_first_start_is_resumed_only_by_the_same_pin() {
    use crate::{Service, ServiceConfig, check_databases};

    let home = super::Dir::new();
    let partial = home.join("partial");
    write(
        &partial,
        "CREATE TABLE effect_sql_migrations (migration_id INTEGER, name TEXT);
         INSERT INTO effect_sql_migrations VALUES (1, 'first');",
    );
    let t3 = home.join("t3-command");
    super::executable(
        &t3,
        &format!(
            "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 't3 v{}'; exit 0; fi\n\
             echo run >> \"$T3CODE_HOME/runs\"\n\
             mkdir -p \"$T3CODE_HOME/userdata\"\n\
             cp '{}/statev2.sqlite' \"$T3CODE_HOME/userdata/\"\nexit 1\n",
            crate::t3_version(),
            partial.display()
        ),
    );
    let data = home.join("data");
    let start = || async {
        let config = ServiceConfig {
            home: data.clone(),
            t3: t3.clone(),
            relay: Default::default(),
            liq: Default::default(),
            acp_agents: vec![],
        };
        Service::start(config).await.err().unwrap()
    };
    let runs = || super::read(&data.join("t3/runs")).lines().count();
    start().await;
    let first = runs();
    let meta = data.join("meta-harness.sqlite");
    std::fs::write(&meta, "").unwrap();
    assert_eq!(check_databases(&data), Ok(()));
    start().await;
    assert!(runs() > first);
    assert_ne!(std::fs::read(&meta).unwrap(), b"");

    let marker = data.join("being-created");
    let before = runs();
    let served =
        "CREATE TABLE auth_pairing_links (id TEXT); INSERT INTO auth_pairing_links VALUES ('one')";
    write(&data.join("t3/userdata"), served);
    assert!(start().await.contains("cannot open"));
    assert!(marker.exists() && check_databases(&data).is_err());
    assert_eq!(runs(), before);
    let folder = data.join("t3/userdata");
    std::fs::write(folder.join("statev2.sqlite"), "damaged").unwrap();
    assert!(start().await.contains("cannot open"));
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("server-owner.sqlite"), "").unwrap();
    let foreign = Connection::open(&meta).unwrap();
    start().await;
    let form = |form: i64| foreign.pragma_update(None, "user_version", form);
    let current: i64 = foreign
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    form(current - 1).unwrap();
    assert!(check_databases(&data).is_err());
    form(current).unwrap();
    std::fs::write(&marker, "0.1.17").unwrap();
    let refused = check_databases(&data).unwrap_err();
    assert!(refused.contains("T3 0.1.17 did not finish"), "{refused}");
    std::fs::remove_file(&marker).unwrap();
    let before = runs();
    assert!(start().await.contains("cannot open"));
    assert_eq!(runs(), before);
}

#[cfg(unix)]
#[tokio::test]
async fn a_trial_refuses_incompatible_meta_before_t3_opens_its_database() {
    use crate::{Service, ServiceConfig, Trial, store::Store};

    let home = super::Dir::new();
    let path = home.join("meta-harness.sqlite");
    let store = Store::open(&path).unwrap();
    store.db().pragma_update(None, "user_version", 2).unwrap();
    drop(store);
    let before = std::fs::read(&path).unwrap();
    let t3 = home.join("t3-command");
    super::fake_t3(&t3, r#"touch "$T3CODE_HOME/migrated""#).await;
    let config = ServiceConfig {
        home: home.to_path_buf(),
        t3,
        relay: Default::default(),
        liq: Default::default(),
        acp_agents: vec![],
    };
    let trial = Trial {
        verify_backup: |_| Ok(()),
        prepared: Box::pin(async { panic!("incompatible store reached preparation") }),
        started: Box::new(|| panic!("no work may start")),
    };
    assert!(Service::start_on_trial(config, trial).await.is_err());
    assert!(std::fs::read(&path).unwrap() == before);
    assert!(!home.join("t3/migrated").exists());
}
