use std::os::unix::fs::PermissionsExt;
use std::process::Stdio;

use meta_harness_core::{Trial, undo};
use rusqlite::{Connection, OpenFlags};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
use tokio::process::Child;

use super::*;

const COPIES: &str = "before-update";

struct Stopped {
    _dir: tempdir::Dir,
    home: PathBuf,
}

impl Stopped {
    async fn with_a_running_thread() -> Self {
        let (dir, repo, home) = fixture();
        std::fs::create_dir(&home).unwrap();
        std::fs::write(home.join("resumes-sessions"), "").unwrap();
        let (service, host) = start_service(&home).await;
        let project = host.project(&repo).await.unwrap();
        let first = start("say-wait", Workspace::Checkout, Permissions::FullAccess);
        let thread = project.start(first).await.unwrap();
        wait(&thread, |s| {
            s.transcript.iter().any(|item| item.text == "Waiting.")
        })
        .await;
        service.stop().await;
        let stopped = Self { _dir: dir, home };
        let _ = std::fs::remove_file(stopped.published());
        trial_copies(&stopped.home);
        stopped
    }

    fn data(&self) -> PathBuf {
        self.home.join("t3/userdata")
    }

    fn published(&self) -> PathBuf {
        self.data().join("server-runtime.json")
    }

    fn count(&self, folder: &str, sql: &str) -> i64 {
        let file = self.data().join(folder).join("statev2.sqlite");
        let db = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        db.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    fn claims(&self) -> i64 {
        const CLAIMS: &str =
            "SELECT COALESCE(SUM(attempt_count), 0) FROM orchestration_v2_effect_outbox";
        self.count("", CLAIMS) - self.count(COPIES, CLAIMS)
    }

    fn could_not_publish(&self) -> bool {
        let trace = std::fs::read(self.data().join("logs/server.trace.ndjson")).unwrap_or_default();
        String::from_utf8_lossy(&trace).contains("Failed to persist server runtime state")
    }

    async fn undo(&self) -> Result<(), String> {
        undo(&self.home, COPIES).await
    }

    async fn start(
        &self,
        t3: PathBuf,
        prepared: impl Future<Output = Result<(), String>> + Send + 'static,
    ) -> (Result<Service, String>, bool) {
        let config = ServiceConfig {
            t3,
            ..service_config(&self.home)
        };
        let (started, starts) = std::sync::mpsc::channel();
        let trial = Trial {
            verify_backup: |home| {
                trial_copies(home);
                Ok(())
            },
            prepared: Box::pin(prepared),
            started: Box::new(move || started.send(()).unwrap()),
        };
        let service = Service::start_on_trial(config, trial).await;
        (service, starts.try_recv().is_ok())
    }
}

fn stand_in(folder: &Path, script: &str) -> PathBuf {
    let t3 = folder.join("stand-in-t3");
    std::fs::write(&t3, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&t3, std::fs::Permissions::from_mode(0o755)).unwrap();
    t3
}

async fn held_at_its_go(t3: &Path, home: &Path) -> Result<Child, String> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/t3_trial.py");
    let mut held = tokio::process::Command::new("/usr/bin/python3")
        .arg(script)
        .arg(t3)
        .arg(home.join("t3"))
        .arg(t3_version())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = tokio::io::BufReader::new(held.stdout.take().unwrap());
    let mut said = String::new();
    output.read_line(&mut said).await.unwrap();
    if said == "prepared\n" {
        return Ok(held);
    }
    output.read_to_string(&mut said).await.unwrap();
    Err(said)
}

async fn prepared(stopped: &Stopped) -> Child {
    let held = held_at_its_go(&t3(), &stopped.home).await;
    let held = held.unwrap_or_else(|said| panic!("{said}"));
    assert!(!stopped.published().exists());
    assert_eq!(stopped.claims(), 0);
    held
}

#[tokio::test]
async fn a_t3_that_ends_before_it_is_prepared_says_why() {
    let dir = tempdir::Dir::new();
    std::fs::create_dir(dir.path().join("t3")).unwrap();
    let ending = stand_in(dir.path(), "echo 'no room' >&2\nexit 7");
    assert_eq!(
        held_at_its_go(&ending, dir.path()).await.unwrap_err(),
        "T3 ended with exit code 7 before it was prepared:\nno room\n"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn t3_claims_work_and_publishes_itself_only_after_its_go() {
    let stopped = Stopped::with_a_running_thread().await;
    let mut held = prepared(&stopped).await;
    let unknown = stopped.undo().await.unwrap_err();
    assert!(unknown.contains("T3 still runs"), "{unknown}");
    drop(held.stdin.take());
    assert!(held.wait().await.unwrap().success());
    assert_eq!(stopped.undo().await, Ok(()));

    let mut held = prepared(&stopped).await;
    let mut go = held.stdin.take().unwrap();
    go.write_all(b"go\n").await.unwrap();
    settle("T3 published", async || {
        stopped.published().exists().then_some(())
    })
    .await;
    settle("the interrupted thread claimed", async || {
        (stopped.claims() > 0).then_some(())
    })
    .await;
    drop(go);
    assert!(held.wait().await.unwrap().success());
    assert!(stopped.undo().await.is_err(), "T3 was published");
    std::fs::remove_file(stopped.published()).unwrap();
    assert!(stopped.undo().await.is_err(), "the thread went on");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trial_migrates_first_and_tells_when_t3_runs() {
    let stopped = Stopped::with_a_running_thread().await;
    std::fs::write(stopped.published(), "{}").unwrap();
    let published = stopped.published();
    let prepared = async move {
        assert!(!published.exists());
        Err("no room.".to_owned())
    };
    let (refused, started) = stopped.start(t3(), prepared).await;
    assert_eq!(
        (refused.err().as_deref(), started),
        (Some("no room."), false)
    );
    assert_eq!(stopped.undo().await, Ok(()));

    let (service, started) = stopped.start(t3(), async { Ok(()) }).await;
    assert!(started);
    let host = remote::Host::connect(&stopped.home, "contract").await;
    assert_eq!(
        host.unwrap().status().await.unwrap().t3_version,
        t3_version()
    );
    service.unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_t3_that_ends_before_its_go_leaves_nothing_behind() {
    let stopped = Stopped::with_a_running_thread().await;
    let script = "[ \"$1\" = serve ] && exit 1\nexec \"$META_HARNESS_T3\" \"$@\"";
    let broken = stand_in(&stopped.home, script);
    let (service, started) = stopped.start(broken, async { Ok(()) }).await;
    assert!(service.err().unwrap().contains("before it listened"));
    assert!(!started);
    assert_eq!(stopped.undo().await, Ok(()));
}

#[tokio::test]
async fn a_t3_that_cannot_publish_itself_may_have_gone_on() {
    let stopped = Stopped::with_a_running_thread().await;
    std::fs::create_dir_all(stopped.published().join("in the way")).unwrap();
    assert!(!stopped.could_not_publish());
    let (migrated, serves) = tokio::sync::oneshot::channel();
    let prepared = async move { migrated.send(()).map_err(|()| "nobody waits".to_owned()) };
    let goes_on = async {
        serves.await.unwrap();
        settle("T3 went on without publishing itself", async || {
            (stopped.could_not_publish() && stopped.claims() > 0).then_some(())
        })
        .await;
        tokio::time::pause();
    };
    let ((service, started), ()) = tokio::join!(stopped.start(t3(), prepared), goes_on);
    tokio::time::resume();
    let error = service.err().unwrap();
    assert!(
        error.contains("did not start listening within 30 s"),
        "{error}"
    );
    assert!(!started);
    std::fs::remove_dir_all(stopped.published()).unwrap();
    assert!(stopped.undo().await.is_err());
}

#[tokio::test]
async fn ordinary_start_recovers_a_hot_journal_under_the_home_lock() {
    let dir = tempdir::Dir::new();
    let home = dir.path();
    let config = service_config(home);
    Service::start(config.clone()).await.unwrap().stop().await;
    let databases = [
        home.join("meta-harness.sqlite"),
        home.join("t3/userdata/statev2.sqlite"),
    ];
    let journals = databases
        .each_ref()
        .map(|path| path.with_extension("sqlite-journal"));
    for (path, journal) in databases.iter().zip(&journals) {
        let db = Connection::open(path).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode = DELETE;
             CREATE TABLE marker(value TEXT);
             INSERT INTO marker VALUES ('committed');
             BEGIN IMMEDIATE;
             UPDATE marker SET value = 'interrupted';",
        )
        .unwrap();
        db.cache_flush().unwrap();
        let interrupted = std::fs::read(path).unwrap();
        let hot = std::fs::read(journal).unwrap();
        drop(db);
        std::fs::write(path, interrupted).unwrap();
        std::fs::write(journal, hot).unwrap();
    }
    assert!(meta_harness_core::check_databases(home).is_err());
    let refused = Service::start_if(config.clone(), || Err("blocked".to_owned())).await;
    assert_eq!(refused.err().as_deref(), Some("blocked"));
    assert!(journals.iter().all(|journal| journal.exists()));
    Service::start(config).await.unwrap().stop().await;
    assert!(journals.iter().all(|journal| !journal.exists()));
    for path in databases {
        let db = Connection::open(path).unwrap();
        let value: String = db
            .query_row("SELECT value FROM marker", [], |row| row.get(0))
            .unwrap();
        assert_eq!(value, "committed");
    }
}

#[tokio::test]
async fn a_wrong_t3_cannot_serve_or_migrate_retained_data() {
    let dir = tempdir::Dir::new();
    let home = dir.path();
    let mut config = service_config(home);
    Service::start(config.clone()).await.unwrap().stop().await;
    config.t3 = stand_in(
        home,
        r#"
if [ "$1" = --version ] && [ ! -e "$T3CODE_HOME/userdata/statev2.sqlite" ]; then
    echo 't3 v9.9.9'
    exit 0
fi
touch "$0.opened"
exit 1"#,
    );
    let ordinary = Service::start(config.clone()).await;
    let trial = Trial {
        verify_backup: |home| {
            trial_copies(home);
            Ok(())
        },
        prepared: Box::pin(async { panic!("no migration") }),
        started: Box::new(|| panic!("no server")),
    };
    let upgrade = Service::start_on_trial(config, trial).await;
    assert!(!home.join("stand-in-t3.opened").exists());
    for result in [ordinary, upgrade] {
        let error = result.err().unwrap();
        assert!(error.contains(t3_version()), "{error}");
    }
}
