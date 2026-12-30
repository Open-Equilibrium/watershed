use std::fs;

use super::*;

const NEXT_STEP: &str = "Nothing was changed. Keep using the Meta-Harness you had before";

#[test]
fn isolated_children_remain_visible_to_the_test_runner() {
    let dir = tempdir::Dir::new();
    let output = isolated(Path::new("/bin/sh"), dir.path())
        .args(["-c", r#"printf %s "$WATERSHED_TEST_USER_HOME""#])
        .output()
        .unwrap();
    assert_eq!(
        output.stdout,
        std::env::var(RUNNER_HOME).unwrap().as_bytes()
    );
}

#[tokio::test]
async fn retry_opens_the_verified_meta_store_without_reinitializing_it() {
    let dir = tempdir::Dir::new();
    let home = dir.path();
    let config = service_config(home);
    let unfinished = ServiceConfig {
        t3: home.join("missing"),
        ..config.clone()
    };
    assert!(Service::start(unfinished).await.is_err());
    let meta = home.join("meta-harness.sqlite");
    sqlite(&meta)
        .execute_batch(
            "CREATE TRIGGER already_initialized BEFORE INSERT ON revision
             WHEN NEW.number = 0 BEGIN SELECT RAISE(ABORT, 'already initialized'); END;",
        )
        .unwrap();
    Service::start(config).await.unwrap().stop().await;
}

#[tokio::test]
async fn ordinary_start_refuses_a_legacy_meta_schema_even_without_t3() {
    let dir = tempdir::Dir::new();
    let home = dir.path();
    let mut config = service_config(home);
    config.t3 = home.join("missing");
    assert!(Service::start(config.clone()).await.is_err());
    let meta = home.join("meta-harness.sqlite");
    assert!(!home.join("t3/userdata/statev2.sqlite").exists());
    meta_harness_core::check_databases(home).unwrap();
    sqlite(&meta)
        .execute_batch("ALTER TABLE agent_profile ADD COLUMN move_failed TEXT")
        .unwrap();
    let before = fs::read(&meta).unwrap();
    let denied = Service::start(config).await;
    assert!(
        fs::read(&meta).unwrap() == before,
        "the legacy column was dropped"
    );
    assert!(denied.err().unwrap().contains(NEXT_STEP));
    assert!(meta_harness_core::check_databases(home).is_err());
}

#[tokio::test]
async fn invoking_try_directly_cannot_migrate_retained_data() {
    let dir = tempdir::Dir::new();
    let home = dir.path();
    let mut config = service_config(home);
    config.t3 = home.join("missing");
    assert!(Service::start(config).await.is_err());
    let meta = home.join("meta-harness.sqlite");
    sqlite(&meta)
        .execute_batch("ALTER TABLE baseline DROP COLUMN deleted")
        .unwrap();
    let before = fs::read(&meta).unwrap();
    let reply = direct_trial(home, Path::new("/usr/bin/false")).await;
    assert!(
        fs::read(&meta).unwrap() == before,
        "the missing column was added"
    );
    assert!(reply.contains("backup and trial"), "{reply}");
}

#[tokio::test]
async fn an_uninstalled_trial_cannot_open_even_current_t3_data() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir::Dir::new();
    let home = dir.path();
    Service::start(service_config(home))
        .await
        .unwrap()
        .stop()
        .await;
    meta_harness_core::check_databases(home).unwrap();
    let marker = home.join("t3/ran");
    let probe = home.join("probe");
    fs::write(&probe, "#!/bin/sh\ntouch \"$T3CODE_HOME/ran\"\nexit 1\n").unwrap();
    fs::set_permissions(&probe, fs::Permissions::from_mode(0o755)).unwrap();
    let reply = direct_trial(home, &probe).await;
    assert!(!marker.exists(), "T3 was allowed to open retained data");
    assert!(reply.contains("backup and trial"), "{reply}");
}

#[tokio::test]
async fn an_unfinished_t3_database_is_resumed_only_until_t3_has_served() {
    let dir = tempdir::Dir::new();
    let home = dir.path();
    let created = isolated(&t3(), home)
        .args(["auth", "session", "list", "--json"])
        .output()
        .unwrap();
    assert!(created.status.success());
    let marker = home.join("being-created");
    let unfinished = || {
        fs::write(&marker, meta_harness_core::t3_version()).unwrap();
        sqlite(&home.join("t3/userdata/statev2.sqlite"))
            .execute_batch(
                "DELETE FROM effect_sql_migrations
                 WHERE migration_id = (SELECT max(migration_id) FROM effect_sql_migrations)",
            )
            .unwrap();
        meta_harness_core::check_databases(home)
    };
    assert_eq!(unfinished(), Ok(()));
    fs::remove_dir_all(home.join("t3")).unwrap();
    let started = Service::start(service_config(home)).await.unwrap();
    started.stop().await;
    assert!(!marker.exists());
    assert!(unfinished().unwrap_err().contains("cannot open"));
}

async fn direct_trial(home: &Path, binary: &Path) -> String {
    use std::process::Stdio;
    let mut command = isolated(Path::new(env!("CARGO_BIN_EXE_meta")), home);
    command
        .args(["launch", "try"])
        .env("META_HARNESS_HOME", home)
        .env("META_HARNESS_T3", binary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = tokio::process::Command::from(command)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let reply = lines.next_line().await.unwrap().unwrap();
    assert!(!child.wait().await.unwrap().success());
    reply
}

#[tokio::test]
async fn ordinary_start_checks_the_locked_home_before_opening_either_database() {
    let dir = tempdir::Dir::new();
    let home = dir.path();
    let config = service_config(home);
    let meta = home.join("meta-harness.sqlite");
    let t3 = home.join("t3/userdata/statev2.sqlite");
    let denied = Service::start_if(config.clone(), || {
        fs::write(&t3, "unknown").unwrap();
        Ok(())
    })
    .await;
    assert!(!meta.exists());
    assert_eq!(fs::read(&t3).unwrap(), b"unknown");
    assert!(denied.err().unwrap().contains("T3"));

    fs::remove_file(&t3).unwrap();
    Service::start(config.clone()).await.unwrap().stop().await;
    Service::start(config.clone()).await.unwrap().stop().await;
    let store = sqlite(&meta);
    let version: i64 = store
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    store
        .pragma_update(None, "user_version", version + 1)
        .unwrap();
    let before = fs::read(&meta).unwrap();
    assert!(Service::start(config.clone()).await.is_err());
    assert!(fs::read(&meta).unwrap() == before);
    store.pragma_update(None, "user_version", version).unwrap();
    drop(store);
    meta_harness_core::check_databases(home).unwrap();

    let db = sqlite(&t3);
    db.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    let original = fs::read(&t3).unwrap();
    db.execute(
        "UPDATE effect_sql_migrations SET name = 'unknown' WHERE migration_id = 1",
        [],
    )
    .unwrap();
    assert!(
        fs::read(&t3).unwrap() == original,
        "the change is only in the WAL"
    );
    assert!(meta_harness_core::check_databases(home).is_err());
    db.execute(
        "DELETE FROM effect_sql_migrations WHERE migration_id = 1",
        [],
    )
    .unwrap();
    drop(db);
    let before = fs::read(&meta).unwrap();
    let denied = Service::start(config).await;
    assert!(denied.err().unwrap().contains("T3"));
    assert!(fs::read(meta).unwrap() == before);
}

#[tokio::test(flavor = "multi_thread")]
async fn launcher_trials_with_the_current_t3_pin() {
    let dir = tempdir::Dir::new();
    let output = isolated(&t3(), dir.path())
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        format!("t3 v{}", meta_harness_core::t3_version())
    );
    for outcome in [
        Outcome::Success,
        Outcome::BeforeWork,
        Outcome::AfterWork,
        Outcome::Incompatible,
    ] {
        trial(outcome).await;
    }
}

fn isolated(binary: &Path, home: &Path) -> std::process::Command {
    let mut command = isolated_command(binary, home);
    command
        .env("T3CODE_HOME", home.join("t3"))
        .env("T3CODE_TELEMETRY_ENABLED", "false")
        .env("T3CODE_OTEL_SDK_DISABLED", "true");
    command
}

#[derive(Clone, Copy, PartialEq)]
enum Outcome {
    Success,
    BeforeWork,
    AfterWork,
    Incompatible,
}

async fn trial(outcome: Outcome) {
    use std::cell::Cell;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Stdio;
    use tokio::process::Command;

    let dir = tempdir::Dir::new();
    let home = dir.path().join("home");
    let config = service_config(&home);
    let data = home.join("t3/userdata");
    let meta = home.join("meta-harness.sqlite");
    let database = data.join("statev2.sqlite");
    let unfinished = ServiceConfig {
        t3: home.join("missing"),
        ..config.clone()
    };
    assert!(Service::start(unfinished).await.is_err());
    assert!(meta.is_file() && !database.exists());
    meta_harness_core::check_databases(&home).unwrap();
    let open_current = || {
        let opened = isolated(&config.t3, &home)
            .args(["auth", "session", "list", "--json"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(opened.success());
        assert_eq!(migration(&database), 185);
    };
    open_current();
    let contents = || [&meta, &database].map(|file| fs::read(file).unwrap());
    meta_harness_core::check_databases(&home).unwrap();

    if outcome == Outcome::Incompatible {
        sqlite(&meta)
            .execute_batch(
                "ALTER TABLE agent_profile ADD COLUMN move_failed TEXT;
                 ALTER TABLE baseline DROP COLUMN deleted;",
            )
            .unwrap();
        let before = contents();
        let denied = Service::start(config.clone()).await;
        assert!(denied.err().unwrap().contains(NEXT_STEP));
        assert!(contents() == before);
    }
    let before = contents();

    let installation = Installation::at(dir.path().join("prefix"));
    let old = "1.0.0_1";
    let new = "1.1.0_1";
    for folder in [old, new] {
        let folder = installation.versions().join(folder);
        fs::create_dir_all(folder.join("bin")).unwrap();
        fs::write(folder.join("bundle-info"), "").unwrap();
        for program in ["meta", "liq", "meta-launcher"] {
            let path = folder.join("bin").join(program);
            if program == "meta" {
                fs::copy(env!("CARGO_BIN_EXE_meta"), path).unwrap();
            } else {
                std::os::unix::fs::symlink("/bin/sh", path).unwrap();
            }
        }
    }
    let state = installation.versions().join("state.json");
    fs::write(&state, json!({"current": old}).to_string()).unwrap();
    let request = json!({"type": "update", "to": new, "home": home, "databases": [home, data]});
    let broken = dir.path().join("fail-after-migration");
    fs::write(
        &broken,
        "#!/bin/sh\n[ -n \"$WATERSHED_TEST_USER_HOME\" ] || exit 2\n[ \"$1\" = serve ] && exit 1\nexec \"$PIN\" \"$@\"\n",
    )
    .unwrap();
    fs::set_permissions(&broken, fs::Permissions::from_mode(0o755)).unwrap();
    let requested = Cell::new(false);
    let tried = Cell::new(false);
    let undo = Cell::new(false);
    let launcher = Launcher {
        installation: installation.clone(),
        command: |folder: &str, verb: &str| {
            if (folder, verb) == (old, "serve") {
                let mut driver = Command::new("/bin/sh");
                if requested.replace(true) {
                    driver.args(["-c", "exit 0"]);
                } else {
                    driver.args(["-c", "echo \"$0\"; cat", &request.to_string()]);
                }
                return Ok(driver);
            }
            if verb == "try" {
                tried.set(true);
            }
            if verb == "undo" {
                undo.set(true);
                assert_eq!(migration(&database), 185);
                assert!(!data.join("server-runtime.json").exists());
                for file in [&meta, &database] {
                    sqlite(file)
                        .execute("CREATE TABLE trial_only (id INTEGER)", [])
                        .unwrap();
                }
                assert!(contents().iter().zip(&before).all(|(now, old)| now != old));
                if outcome == Outcome::AfterWork {
                    sqlite(&database)
                        .execute(
                            "INSERT INTO orchestration_v2_effect_outbox
                         (effect_id,command_id,thread_id,effect_type,payload_json,status,
                          attempt_count,available_at,created_at,updated_at)
                         VALUES ('claimed','c','t','test','{}','succeeded',1,'now','now','now')",
                            [],
                        )
                        .unwrap();
                }
            }
            let mut command = Command::from(isolated_command(
                &installation.program(folder, "meta")?,
                dir.path(),
            ));
            let fail = verb == "try" && matches!(outcome, Outcome::BeforeWork | Outcome::AfterWork);
            command
                .args(["launch", verb])
                .env("META_HARNESS_HOME", &home)
                .env("META_HARNESS_T3", if fail { &broken } else { &config.t3 })
                .env("PIN", &config.t3);
            Ok(command)
        },
        limits: Limits::default(),
    };
    let ready = async {
        loop {
            if installation.state().unwrap().unwrap().last.is_some()
                && let Ok(host) = remote::Host::connect(&home, "contract").await
            {
                assert_eq!(host.status().await.unwrap().t3_version, "0.1.18");
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    let ended = tokio::time::timeout(Duration::from_secs(120), launcher.run(ready)).await;
    assert_eq!(ended.unwrap(), Ok(0));
    let state = installation.state().unwrap().unwrap();
    let last = state.last.unwrap();
    assert!(tried.get(), "{last:?}");
    assert_eq!(
        last.failed.is_some(),
        outcome != Outcome::Success,
        "{last:?}"
    );
    if outcome == Outcome::Incompatible {
        assert!(!undo.get(), "the trial reached T3 startup");
        assert!(!last.kept);
        assert_eq!(state.current, old);
        assert!(contents() == before);
        return;
    }
    assert_eq!(undo.get(), outcome != Outcome::Success);
    assert_eq!(last.kept, outcome != Outcome::BeforeWork);
    if outcome == Outcome::BeforeWork {
        assert_eq!(state.current, old);
        assert!(
            contents() == before,
            "both databases must return byte for byte"
        );
        open_current();
    } else {
        assert_eq!(state.current, new);
        assert_eq!(migration(&database), 185);
        assert!(
            sqlite(&meta)
                .prepare("SELECT move_failed FROM agent_profile")
                .is_err()
        );
        sqlite(&meta)
            .prepare("SELECT deleted FROM baseline")
            .unwrap();
        meta_harness_core::check_databases(&home).unwrap();
        for (file, bytes) in [&meta, &database].iter().zip(before) {
            let backup = file
                .parent()
                .unwrap()
                .join("before-update")
                .join(file.file_name().unwrap());
            assert!(fs::read(backup).unwrap() == bytes);
        }
        if outcome == Outcome::AfterWork {
            let count = sqlite(&database).query_row(
                "SELECT attempt_count FROM orchestration_v2_effect_outbox WHERE effect_id='claimed'",
                [], |row| row.get::<_, i64>(0));
            assert_eq!(count, Ok(1));
            sqlite(&meta).prepare("SELECT * FROM trial_only").unwrap();
        }
    }
}

fn migration(database: &Path) -> i64 {
    sqlite(database)
        .query_row(
            "SELECT max(migration_id) FROM effect_sql_migrations",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn the_service_installer_reports_lock_refusal_before_touching_the_task() {
    let dir = tempdir::Dir::new();
    let installation = Installation::at(dir.path().join("prefix"));
    let _held = installation.hold().unwrap();
    let binary = installation.versions().join("1.0.0_1/bin/meta");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_meta"), &binary).unwrap();
    let output = isolated(&binary, dir.path())
        .args(["service", "install"])
        .env("META_HARNESS_HOME", dir.path().join("home"))
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&output.stderr).contains("Another installation"));
    assert_eq!(output.status.code(), Some(4));
}
