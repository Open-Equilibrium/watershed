use std::fs;
use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use tokio::process::Command;

use super::fake::{DATABASE, HOME, LOG, NEW_DATABASE, Root, T3_DATABASE, T3_LOG, files};
use crate::installation::{Phase, Update};
use crate::launcher::{Running, holding};
use crate::{DATABASES, FromVersion, Installation, Outcome, open_home};

const HOME_FILES: [&str; 3] = ["meta-harness.sqlite", "meta-harness.sqlite-wal", "t3"];

fn home_files(root: &Root) -> Vec<String> {
    let mut names = files(&root.path(HOME));
    names.retain(|name| name != "service.lock");
    names
}

fn updating(old: &str, new: &str) -> Root {
    let root = Root::new();
    root.install("1.4.0", old).unwrap();
    let to = root.place("1.5.0", new);
    root.put("ask", &to);
    root
}

fn assert_put_back(root: &Root, database: &str) {
    assert_eq!(root.read(DATABASE).as_deref(), Some(database));
    for file in [LOG, T3_DATABASE, T3_LOG] {
        assert_eq!(root.read(file).as_deref(), Some("before"), "{file}");
    }
    assert_eq!(root.read(NEW_DATABASE), None);
    assert_eq!(home_files(root), HOME_FILES);
    let state = root.state();
    assert_eq!(state.current, "1.4.0_1");
    assert_eq!(state.update, None);
}

fn failure(root: &Root) -> String {
    let Outcome { to, kept, failed } = root.state().last.unwrap();
    assert_eq!((to.as_str(), kept), ("1.5.0", false));
    failed.unwrap()
}

#[tokio::test]
async fn the_current_version_runs_and_its_exit_code_is_passed_on() {
    let root = Root::new();
    root.install("1.4.0", "ends").unwrap();
    assert_eq!(root.run().await, Ok(7));
    assert_eq!(root.log(), ["1.4.0 serve"]);
}

#[tokio::test]
async fn an_update_that_starts_is_kept() {
    let root = updating("changes on its way out", "changes the databases\nends");
    root.place("1.3.0", "");
    assert_eq!(root.run().await, Ok(7));
    assert_eq!(
        root.log(),
        [
            "1.4.0 serve",
            "1.4.0 stops",
            "1.4.0 settle",
            "1.5.0 try",
            "1.5.0 begins",
        ]
    );
    let state = root.state();
    assert_eq!(state.previous.as_deref(), Some("1.4.0_1"));
    let last = state.last.unwrap();
    assert_eq!((last.kept, last.failed), (true, None));
    assert_eq!(root.read(DATABASE).as_deref(), Some("after"));
    assert_eq!(root.read(NEW_DATABASE).as_deref(), Some("after"));
    let versions = files(&root.installation().versions());
    let kept = [".lock", "1.4.0_1", "1.5.0_1", "launcher", "state.json"];
    assert_eq!(versions, kept);
}

#[tokio::test]
async fn an_update_that_does_not_start_puts_the_databases_and_the_version_back() {
    for (does, reason) in [
        ("fails", "Meta-Harness 1.5.0 did not start: no room."),
        (
            "crashes",
            "Meta-Harness 1.5.0 did not start: it ended with exit code 3.",
        ),
        (
            "fails after it began",
            "Meta-Harness 1.5.0 did not start: no T3.",
        ),
    ] {
        let root = updating(
            "changes on its way out",
            &format!("changes the databases\n{does}"),
        );
        let stop = root.said("1.5.0 try", "1.4.0 serve");
        assert_eq!(root.launch(stop).await, Ok(0));
        assert_put_back(&root, "last words");
        assert_eq!(failure(&root), reason);
        let begins = root.log().contains(&"1.5.0 begins".to_owned());
        assert_eq!(begins, root.log().contains(&"1.5.0 undo".to_owned()));
    }
}

const ENDS: &str = "FAKE_ENDS_WITH_A_REASON";

#[test]
fn a_version_that_says_why_and_ends() {
    if std::env::var_os(ENDS).is_some() {
        let reason = "no T3.".to_owned();
        let failed = serde_json::to_string(&FromVersion::Failed { reason }).unwrap();
        println!("\n{failed}");
        std::process::exit(1);
    }
}

#[tokio::test]
async fn a_reason_is_heard_though_the_version_has_ended_since() {
    let program = std::env::current_exe().unwrap();
    let (mut open_while_it_runs, held_by_it) = std::io::pipe().unwrap();
    let mut command = Command::new(&program);
    let name = "tests::launcher::a_version_that_says_why_and_ends";
    command
        .args(["--exact", name, "--nocapture"])
        .env(ENDS, "")
        .stderr(held_by_it);
    let root = Root::new();
    let folder = root.place("1.0.0", "");
    let lock = root.installation().running(&folder).unwrap();
    let mut version = Running::start(command, lock).unwrap();
    open_while_it_runs.read_to_end(&mut Vec::new()).unwrap();
    let ready = version.until(&FromVersion::Ready).await;
    assert_eq!(ready, Err("no T3.".to_owned()));
}

#[tokio::test]
async fn a_refused_trial_keeps_unbacked_databases_and_live_work_across_restart() {
    for interrupted in [false, true] {
        let root = updating(
            "",
            if interrupted {
                "backup mismatch\nhangs"
            } else {
                "backup mismatch"
            },
        );
        if interrupted {
            assert_eq!(
                root.launch(root.noted("1.5.0 refused backup", 1)).await,
                Ok(0)
            );
            root.does("1.4.0", "ends");
            super::disk::fail_once(
                &root.0,
                |step| matches!(step, crate::files::Step::Write { file, .. } if file.ends_with("state.next")),
            );
            assert!(root.run().await.unwrap_err().contains("injected failure"));
            assert_eq!(root.run().await, Ok(7));
        } else {
            assert_eq!(
                root.launch(root.said("1.5.0 refused backup", "1.4.0 serve"))
                    .await,
                Ok(0)
            );
        }
        assert_eq!(
            root.read(super::fake::OWNER).as_deref(),
            Some("new database")
        );
        assert_eq!(root.read(T3_LOG).as_deref(), Some("new work"));
        assert_eq!(root.state().current, "1.4.0_1");
        assert!(root.state().update.is_none());
        assert!(!failure(&root).is_empty());
    }
}

#[tokio::test]
async fn a_failed_trial_preserves_work_written_to_an_existing_wal_after_copy() {
    changed_wal(false).await;
}

#[tokio::test]
async fn recovery_preserves_work_written_to_an_existing_wal_after_copy() {
    changed_wal(true).await;
}

async fn changed_wal(restart: bool) {
    let fate = if restart { "hangs" } else { "fails" };
    let root = updating("", &format!("changes existing WAL\n{fate}"));
    if restart {
        assert_eq!(root.launch(root.noted("1.5.0 changed WAL", 1)).await, Ok(0));
        root.does("1.4.0", "ends");
        assert_eq!(root.run().await, Ok(7));
    } else {
        assert_eq!(
            root.launch(root.said("1.5.0 try", "1.4.0 serve")).await,
            Ok(0)
        );
    }
    assert_eq!(root.read(T3_LOG).as_deref(), Some("latest"));
    assert!(root.log().contains(&"1.5.0 refused backup".to_owned()));
    assert_eq!(root.state().current, "1.4.0_1");
    assert!(root.state().update.is_none());
}

#[tokio::test]
async fn announcing_preparation_cannot_replace_backup_verification() {
    let root = updating("", "backup mismatch\nskips verification");
    assert_eq!(
        root.launch(root.said("1.5.0 try", "1.4.0 serve")).await,
        Ok(0)
    );
    assert!(!root.log().contains(&"1.5.0 opened".to_owned()));
    assert_eq!(
        root.read(super::fake::OWNER).as_deref(),
        Some("new database")
    );
    assert_eq!(root.read(T3_LOG).as_deref(), Some("new work"));
}

#[tokio::test]
async fn uncertain_backup_verification_preserves_live_files_and_stops_recovery() {
    let root = updating("ends", "");
    root.interrupted(Phase::Trying, 0);
    root.put("home/before-update/copied-by-meta-harness", "");
    root.put("home/before-update/meta-harness.sqlite", "copy");
    root.put("home/before-update/meta-harness.sqlite-wal", "copy");
    root.put("home/notes.sqlite", "theirs");
    assert!(root.run().await.unwrap_err().contains("inconclusive"));
    assert!(root.log().is_empty());
    assert_eq!(root.read("home/notes.sqlite").as_deref(), Some("theirs"));
    assert_eq!(root.read(DATABASE).as_deref(), Some("before"));
}

#[tokio::test]
async fn an_update_that_never_gets_ready_is_undone() {
    let root = updating("", "changes the databases\nhangs");
    let stop = root.said("1.5.0 try", "1.4.0 serve");
    let trial = Duration::from_millis(300);
    assert_eq!(root.launch_within(trial, stop).await, Ok(0));
    assert_put_back(&root, "before");
    assert_eq!(failure(&root), "Meta-Harness 1.5.0 did not start in time.");
}

#[tokio::test]
async fn an_update_that_cannot_begin_leaves_the_version_running() {
    let root = updating("", "");
    for (to, reason) in [
        ("1.4.0_1", "Meta-Harness 1.4.0 runs already."),
        ("1.6.0_1", "Meta-Harness 1.6.0 is not installed."),
        ("1.5.0", "Meta-Harness 1.5.0 is not installed."),
        (
            "../versions/1.5.0_1",
            "Meta-Harness ../versions/1.5.0 is not installed.",
        ),
    ] {
        root.put("ask", to);
        assert_eq!(root.run().await, Ok(7));
        assert_eq!(
            root.log().last().unwrap(),
            &format!("1.4.0 refused: {reason}")
        );
    }
    root.does("1.4.0", "names no whole folder");
    root.put("ask", "1.5.0_1");
    assert_eq!(root.run().await, Ok(7));
    let relative = root.log().pop().unwrap();
    assert!(relative.contains("not an absolute folder"), "{relative}");
    root.does("1.4.0", "");
    root.put("ask", "1.5.0_1");
    let held = root.installation().hold().unwrap();
    assert_eq!(root.run().await, Ok(7));
    assert!(root.log().last().unwrap().contains("Another installation"));
    drop(held);
    assert_eq!(root.state().update, None);
}

#[tokio::test]
async fn nothing_is_tried_when_the_databases_cannot_be_copied_safely() {
    let unsettled = updating("never settles", "");
    let stop = unsettled.said("1.4.0 settle", "1.4.0 serve");
    assert_eq!(unsettled.launch(stop).await, Ok(0));
    assert_eq!(
        failure(&unsettled),
        "Meta-Harness 1.4.0 did not stop completely."
    );
    assert_put_back(&unsettled, "before");

    let started = |root: &Root| root.log().iter().any(|line| line.starts_with("1.5.0"));
    assert!(!started(&unsettled));

    let unreadable = updating("", "");
    super::disk::cannot_copy(&unreadable.0, unreadable.path(T3_DATABASE));
    let stop = unreadable.said("1.4.0 settle", "1.4.0 serve");
    assert_eq!(unreadable.launch(stop).await, Ok(0));
    assert!(failure(&unreadable).contains("Could not copy the databases"));
    assert_eq!(home_files(&unreadable), HOME_FILES);
    assert!(!started(&unreadable));
}

#[tokio::test]
async fn copies_of_somebody_else_stay_and_nothing_stops() {
    for theirs in ["home/before-update", "home/t3/userdata/before-update/notes"] {
        let root = updating("", "");
        root.put(theirs, "theirs");
        assert_eq!(root.run().await, Ok(7));
        let log = root.log();
        assert_eq!(log.len(), 2, "{log:?}");
        assert!(log[1].contains("did not write"), "{log:?}");
        assert_eq!(root.read(theirs).as_deref(), Some("theirs"));
        assert_eq!(root.state().update, None);
    }
}

#[tokio::test]
async fn a_stop_while_going_back_ends_at_once_and_the_next_start_goes_on() {
    let hangs = "changes the databases\nfails after it began\nhangs on undo";
    let root = updating("ends", hangs);
    root.does("1.4.0", "");
    for times in 1..=2 {
        assert_eq!(root.launch(root.noted("1.5.0 undo", times)).await, Ok(0));
        assert_eq!(root.read(DATABASE).as_deref(), Some("after"));
        assert!(root.state().update.is_some() && root.state().last.is_none());
    }
    root.does("1.5.0", "");
    root.does("1.4.0", "ends");
    assert_eq!(root.run().await, Ok(7));
    assert_put_back(&root, "before");
}

#[tokio::test]
async fn a_version_never_starts_while_the_databases_are_not_back() {
    for (old, whole, phase, then, asks) in [
        ("never settles", true, Phase::Trying, Phase::GoingBack, 2),
        ("", false, Phase::Trying, Phase::Trying, 0),
        ("", false, Phase::GoingBack, Phase::GoingBack, 2),
    ] {
        let root = updating(old, "");
        root.put("home/before-update/meta-harness.sqlite-wal", "copy");
        if whole {
            root.put("home/before-update/meta-harness.sqlite", "copy");
        }
        root.put("home/before-update/copied-by-meta-harness", "");
        fs::create_dir(root.path("home/before-update/verified")).unwrap();
        root.interrupted(phase, 0);
        for _ in 0..2 {
            let error = root.run().await.unwrap_err();
            assert_eq!(whole, !error.contains("is missing"), "{error}");
            assert_eq!(root.state().update.unwrap().phase, then);
        }
        assert_eq!(root.log(), vec!["1.4.0 settle"; asks]);
        for file in [LOG, DATABASE] {
            assert_eq!(root.read(file).as_deref(), Some("before"));
        }
    }
}

#[tokio::test]
async fn a_file_counts_as_back_only_when_its_return_was_recorded() {
    let root = updating("ends", "");
    root.put("home/before-update/copied-by-meta-harness", "");
    root.put("home/before-update/meta-harness.sqlite", "copy");
    root.interrupted(Phase::GoingBack, 1);
    assert_eq!(root.run().await, Ok(7));
    assert_eq!(root.read(LOG).as_deref(), Some("before"));
    assert_eq!(root.read(DATABASE).as_deref(), Some("copy"));
    assert_eq!(root.state().update, None);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_database_whose_name_is_not_utf8_is_refused_before_anything_stops() {
    use std::os::unix::ffi::OsStrExt;
    let root = updating("", "");
    let name = std::ffi::OsStr::from_bytes(b"notes\xff.sqlite");
    fs::write(root.path(HOME).join(name), "").unwrap();
    assert_eq!(root.run().await, Ok(7));
    let log = root.log();
    assert_eq!(log.len(), 2);
    assert!(log[1].contains("not UTF-8"), "{log:?}");
}

#[tokio::test]
async fn the_lock_is_held_until_a_copy_under_way_has_ended() {
    let root = updating("", "");
    let held = Arc::new(root.installation().hold().unwrap());
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let copying = holding(&held, move || wait.recv().map_err(|e| e.to_string()));
    let stop = tokio::time::timeout(Duration::from_millis(1), copying).await;
    assert!(stop.is_err());
    drop(held);
    assert!(root.installation().hold().is_err());
    go.send(()).unwrap();
    drop(root.held());
}

#[tokio::test]
async fn a_stop_during_the_trial_ends_it_and_the_next_start_undoes_it() {
    let root = updating("", "changes the databases\nhangs");
    let stop = root.said("1.5.0 try", "1.5.0 try");
    assert_eq!(root.launch(stop).await, Ok(0));
    assert_eq!(root.log().last().unwrap(), "1.5.0 stops");
    root.does("1.4.0", "ends");
    assert_eq!(root.run().await, Ok(7));
    assert_put_back(&root, "before");
}

#[tokio::test]
async fn no_other_installation_opens_the_home_before_an_interrupted_trial_has_ended() {
    let root = updating("", "changes the databases\nhangs");
    let home = root.path(HOME);
    let other = Installation::at(root.path("other"));
    let stop = root.said("1.5.0 try", "1.5.0 try");
    assert_eq!(root.launch(stop).await, Ok(0));
    for refused in [open_home(&home), other.reserve(&home, &DATABASES)] {
        let refused = refused.unwrap_err();
        let next = format!("`{} serve`", root.installation().launcher().display());
        assert!(refused.contains(&next), "{refused}");
    }
    let (locked, database) = (home.clone(), root.path(DATABASE));
    let returned = Arc::new(std::sync::Mutex::new(false));
    let seen = Arc::clone(&returned);
    super::disk::fail_once(&root.0, move |step| {
        if matches!(step, crate::files::Step::Rename { to, .. } if **to == database) {
            let lock = fs::File::open(locked.join("service.lock")).unwrap();
            *seen.lock().unwrap() = lock.try_lock().is_err();
        }
        false
    });
    root.does("1.4.0", "ends");
    assert_eq!(root.run().await, Ok(7));
    assert!(
        *returned.lock().unwrap(),
        "the home was free during the return"
    );
    assert_put_back(&root, "before");
    assert_eq!(open_home(&home), Ok(()));
    assert_eq!(other.reserve(&home, &DATABASES), Ok(()));
    assert!(open_home(&home).unwrap_err().contains("is gone, delete"));
    assert_eq!(other.reserve(&home, &[]), Ok(()));
    assert_eq!(open_home(&home), Ok(()));
}

#[tokio::test]
async fn an_update_whose_home_was_given_away_puts_nothing_back() {
    let root = updating("", "changes the databases\nhangs");
    let stop = root.said("1.5.0 try", "1.5.0 try");
    assert_eq!(root.launch(stop).await, Ok(0));
    fs::remove_file(root.path("home/trial.json")).unwrap();
    root.does("1.4.0", "ends");
    assert_eq!(root.run().await, Ok(7));
    assert_eq!(root.read(DATABASE).as_deref(), Some("after"));
    let copy = root.read("home/before-update/meta-harness.sqlite");
    assert_eq!(copy.as_deref(), Some("before"));
    assert!(failure(&root).contains("stay as they are"));
}

#[tokio::test]
async fn going_back_leaves_every_file_that_the_trial_does_not_make() {
    let root = updating("", "changes the databases\nhangs");
    root.put("home/notes.sqlite", "old");
    root.put("home/statev2.sqlite", "old");
    let stop = root.said("1.5.0 try", "1.5.0 try");
    assert_eq!(root.launch(stop).await, Ok(0));
    let theirs = [
        "notes.sqlite",
        "notes.SQLITE.backup",
        "statev2.sqlite",
        "statev2.sqlite.old",
        "server-owner.sqlite",
        "t3/userdata/meta-harness.sqlite",
    ];
    for name in theirs {
        root.put(&format!("home/{name}"), "theirs");
    }
    root.does("1.4.0", "ends");
    assert_eq!(root.run().await, Ok(7));
    for name in theirs {
        let path = root.path(HOME).join(name);
        assert_eq!(fs::read_to_string(&path).unwrap(), "theirs", "{name}");
        fs::remove_file(path).unwrap();
    }
    assert_put_back(&root, "before");
}

#[tokio::test]
async fn an_update_whose_threads_may_have_begun_is_kept_and_started_again() {
    let root = updating(
        "",
        "changes the databases\nfails after it began\nhas begun threads",
    );
    let stop = root.said("1.5.0 undo", "1.5.0 serve");
    assert_eq!(root.launch(stop).await, Ok(0));
    let state = root.state();
    assert_eq!((state.current.as_str(), state.update), ("1.5.0_1", None));
    assert_eq!(state.previous.as_deref(), Some("1.4.0_1"));
    let last = state.last.unwrap();
    assert!(last.kept && last.failed.is_some());
    assert_eq!(root.read(DATABASE).as_deref(), Some("after"));
    let copy = root.read("home/before-update/meta-harness.sqlite");
    assert_eq!(copy.as_deref(), Some("before"));
}

#[cfg(unix)]
#[tokio::test]
async fn the_copies_are_as_private_as_their_folder() {
    use std::os::unix::fs::PermissionsExt;
    let root = updating("", "ends");
    let private = |name: &str| fs::metadata(root.path(name)).unwrap().permissions().mode() & 0o777;
    let set = |name: &str, mode| {
        fs::set_permissions(root.path(name), fs::Permissions::from_mode(mode)).unwrap();
    };
    set(HOME, 0o700);
    set(DATABASE, 0o600);
    assert_eq!(root.run().await, Ok(7));
    assert_eq!(private("home/before-update"), 0o700);
    assert_eq!(private("home/before-update/meta-harness.sqlite"), 0o600);
}

#[test]
fn trial_requires_every_copied_file_to_still_match_in_full() {
    let root = updating("", "");
    let installation = root.installation();
    let target = installation.program("1.5.0_1", "meta").unwrap();
    let home = root.path(HOME);
    let check = || installation.check_trial(&target, &home, &[&home], &DATABASES);
    let db = root.path(DATABASE);
    let log = root.path(LOG);
    let mut bytes = vec![0_u8; 131_073];
    fs::write(&db, &bytes).unwrap();
    root.interrupted(Phase::Trying, 0);
    crate::copies::copy(&home, std::slice::from_ref(&home)).unwrap();
    let _held = root.held();
    fs::remove_file(&log).unwrap();
    assert!(check().is_err(), "a vanished WAL would be resurrected");
    fs::write(&log, "before").unwrap();
    *bytes.last_mut().unwrap() = 1;
    fs::write(&db, &bytes).unwrap();
    assert!(check().is_err(), "a change beyond the first buffer");
    *bytes.last_mut().unwrap() = 0;
    fs::write(&db, bytes).unwrap();
    fs::write(&log, "before+").unwrap();
    assert!(check().is_err(), "an appended WAL frame");
    fs::write(&log, "before").unwrap();
    assert_eq!(check(), Ok(()));
}

#[test]
fn only_the_live_trial_target_can_use_complete_copies_of_its_home() {
    let root = updating("", "");
    let installation = root.installation();
    let target = installation.program("1.5.0_1", "meta").unwrap();
    let old = installation.program("1.4.0_1", "meta").unwrap();
    let home = root.path(HOME);
    let check = || installation.check_trial(&target, &home, &[&home], &DATABASES);
    root.interrupted(Phase::Trying, 0);
    crate::copies::copy(&home, std::slice::from_ref(&home)).unwrap();
    assert!(check().is_err());
    let held = root.held();
    assert!(
        installation
            .check_trial(&old, &home, &[&home], &DATABASES)
            .is_err()
    );
    assert!(
        installation
            .check_trial(&target, &root.path("other"), &[&home], &DATABASES)
            .is_err()
    );
    assert!(
        installation
            .check_trial(
                &target,
                &home,
                &[&home, &root.path("home/t3/userdata")],
                &DATABASES
            )
            .is_err()
    );
    root.put("home/another.sqlite", "new");
    assert!(check().is_err());
    fs::remove_file(root.path("home/another.sqlite")).unwrap();
    #[cfg(unix)]
    {
        let copies = home.join(crate::COPIES);
        fs::rename(&copies, root.path("saved")).unwrap();
        std::os::unix::fs::symlink(&home, &copies).unwrap();
        assert!(check().is_err(), "the live files cannot back themselves up");
        fs::remove_file(&copies).unwrap();
        fs::rename(root.path("saved"), &copies).unwrap();
        let linked = root.path(DATABASE);
        fs::rename(&linked, root.path("outside")).unwrap();
        std::os::unix::fs::symlink(root.path("outside"), &linked).unwrap();
        assert!(
            check().is_err(),
            "SQLite would follow the link outside the backup"
        );
        fs::remove_file(&linked).unwrap();
        fs::rename(root.path("outside"), &linked).unwrap();
    }
    assert_eq!(check(), Ok(()));
    assert!(check().is_err());
    drop(held);
    crate::copies::copy(&home, std::slice::from_ref(&home)).unwrap();
    root.interrupted(Phase::Begun, 0);
    let _held = root.held();
    assert!(check().is_err());
}

impl Root {
    fn interrupted(&self, phase: Phase, returning: usize) {
        let held = self.held();
        let mut state = self.state();
        state.update = Some(Update {
            to: "1.5.0_1".to_owned(),
            home: self.path(HOME),
            databases: vec![self.path(HOME)],
            phase,
            copied: vec![self.path(LOG), self.path(DATABASE)],
            returning,
            failed: None,
        });
        held.record(&state).unwrap();
        let home = self.path(HOME);
        self.installation().reserve(&home, &DATABASES).unwrap();
    }

    async fn noted(&self, line: &str, times: usize) {
        while self.log().iter().filter(|noted| *noted == line).count() < times {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    async fn said(&self, first: &str, then: &str) {
        loop {
            let log = self.log();
            let after = log.iter().skip_while(|line| *line != first);
            if after.into_iter().any(|line| line == then) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

#[test]
fn mixed_case_databases_and_sidecars_require_copies_and_roll_back() {
    let root = updating("", "");
    let data = root.path("other/t3/userdata");
    fs::create_dir_all(&data).unwrap();
    let folders = [data.clone()];
    let makes = DATABASES.map(str::to_owned);
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let path = data.join(format!("statev2.SQLITE{suffix}"));
        fs::write(&path, "before").unwrap();
        assert!(!crate::copies::covered(&data, &[]), "{suffix}");
        let copied = crate::copies::copy(&data, &folders).unwrap();
        assert_eq!(copied, std::slice::from_ref(&path));
        assert!(
            !crate::copies::covered(&data, &[]),
            "missing rollback entry"
        );
        assert!(crate::copies::covered(&data, &copied));
        fs::write(&path, "after").unwrap();
        crate::copies::put_back(
            &root.path("other"),
            &folders,
            &copied,
            &makes,
            0,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "before");
        fs::remove_file(path).unwrap();
    }
}
