#[cfg(feature = "test-harness")]
mod disconnected;
mod lifecycle;

use super::*;

const RESULT: &str = "UPDATE ON agent_transfer";
const WORK: &str = "INSERT ON agent_arrival";
const CLEANUP: &str = "DELETE ON agent_arrival";

struct Pair {
    source: Option<Service>,
    receiver: Option<Service>,
    target: remote::Host,
    url: String,
    sender: remote::Host,
    db: rusqlite::Connection,
    thread: String,
    repo: PathBuf,
    there: PathBuf,
    dir: tempdir::Dir,
}

fn recorded(db: &rusqlite::Connection, job: &str) -> Option<String> {
    let sql = "SELECT state FROM agent_transfer WHERE job=?1";
    db.query_row(sql, [job], |row| row.get(0)).ok()
}

fn request(handoff: &str) -> AgentCarry {
    AgentCarry {
        handoff: handoff.into(),
        routines: vec![routine_copy("Morning")],
        ..news_carry()
    }
}

fn altered(handoff: &str) -> AgentCarry {
    let mut profile = request(handoff);
    profile.routines.push(routine_copy("Evening"));
    profile
}

impl Pair {
    async fn moved() -> Self {
        let dir = tempdir::Dir::new();
        let (a, repo, link) = linked_repos(dir.path()).await;
        let thread = moved_from_a(&link, &a, &repo).await;
        Self {
            sender: linked_as(&dir.path().join("a")).await,
            db: store(dir.path(), "b"),
            there: dir.path().join("b"),
            source: Some(link.a.0),
            receiver: Some(link.b.0),
            target: link.b.1,
            url: link.url_b,
            thread,
            repo,
            dir,
        }
    }

    async fn send(&self, job: &str, profile: &AgentCarry) -> Result<(), String> {
        let sent = self.sender.transfer_agent(&self.thread, job, profile);
        sent.await
    }

    async fn unrecorded(&self, job: &str, profile: &AgentCarry) {
        assert!(self.send(job, profile).await.is_err(), "{job}");
        assert_eq!(recorded(&self.db, job), None, "{job}");
    }

    async fn unfinished(&self, job: &str, handoff: &str) {
        for change in [ARRIVAL, CLEANUP] {
            refuse(&self.db, change, "lost");
        }
        assert_refused(self.send(job, &request(handoff)).await, "lost");
        for change in [ARRIVAL, CLEANUP] {
            allow(&self.db, change);
        }
        self.states(&[(job, "unconfirmed")]);
    }

    async fn adopted(&self, handoff: &str) -> Result<bool, String> {
        let job = format!("asked-{handoff}");
        let asked = self.sender.agent_adopted(&self.thread, handoff, &job);
        asked.await
    }

    fn states(&self, expected: &[(&str, &str)]) {
        for (job, state) in expected {
            assert_eq!(recorded(&self.db, job).as_deref(), Some(*state), "{job}");
        }
    }

    async fn nothing_arrived(&self, host: &remote::Host) {
        assert!(host.agents().await.unwrap().is_empty());
        assert!(t3_tasks(&self.there).await.is_empty());
    }

    async fn delete_thread(&self, host: &remote::Host) {
        let project = host.project(&self.repo).await.unwrap();
        deleted::delete(&project, &self.thread).await;
    }

    async fn settled(&self, job: &str) {
        settle("the receiver settles the job by itself", async || {
            (recorded(&self.db, job)? != "pending").then_some(())
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_belongs_to_one_sender_and_one_valid_request() {
    let mut pair = Pair::moved().await;
    let target = &pair.target;
    refuse(&pair.db, "INSERT ON agent_transfer", "refused");
    pair.unrecorded("denied", &request("move-a")).await;
    allow(&pair.db, "INSERT ON agent_transfer");
    for (job, handoff) in [("empty", ""), ("blank", "  "), ("padded", " move-a ")] {
        pair.unrecorded(job, &request(handoff)).await;
        assert!(pair.adopted(handoff).await.is_err());
    }
    pair.nothing_arrived(target).await;
    let first = request("move-a");
    pair.send("job-a", &first).await.unwrap();
    let tasks = t3_tasks(&pair.there).await;
    assert_eq!(tasks.len(), 1);
    pair.send("job-a", &first).await.unwrap();
    assert!(pair.send("job-a", &altered("move-a")).await.is_err());
    pair.unrecorded("different", &altered("move-a")).await;
    let other = carrier(target, &pair.url).await;
    let foreign = other.transfer_agent(&pair.thread, "job-a", &first).await;
    assert!(foreign.is_err());
    let liquid = target.clone().for_liquid();
    assert!(liquid.agent_routines("news-bot").await.unwrap().is_empty());
    let [id, created] = ["id", "createdAt"].map(|key| tasks[0][key].as_str().unwrap());
    let removed = liquid.agent_routine_remove("news-bot", id, created).await;
    assert!(removed.is_err());
    pair.receiver.take().unwrap().stop().await;
    let _restarted = start_service(&pair.there).await;
    pair.states(&[("job-a", "succeeded")]);
    assert_eq!(t3_tasks(&pair.there).await, tasks);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_uncertain_job_is_neither_retried_nor_discarded_for_another_handoff() {
    let mut pair = Pair::moved().await;
    pair.unfinished("uncertain", "move-a").await;
    assert!(pair.adopted("other").await.is_err());
    pair.unrecorded("foreign", &request("other")).await;
    for _ in 0..2 {
        assert!(pair.send("uncertain", &request("move-a")).await.is_err());
        pair.states(&[("uncertain", "unconfirmed")]);
    }
    assert_eq!(count(&pair.db, "agent_arrival"), 1);
    assert!(pair.target.agents().await.unwrap().is_empty());
    assert_eq!(pair.adopted("move-a").await, Ok(false));
    pair.unfinished("newer", "move-b").await;
    pair.receiver.take().unwrap().stop().await;
    let (_service, target) = start_service(&pair.there).await;
    let sender = linked_as(&pair.dir.path().join("a")).await;
    let asked = async |handoff| sender.agent_adopted(&pair.thread, handoff, "asked").await;
    for _ in 0..2 {
        assert_eq!(asked("move-a").await, Ok(false));
        pair.states(&[("uncertain", "failed"), ("newer", "unconfirmed")]);
    }
    assert_eq!(count(&pair.db, "agent_arrival"), 1);
    assert_eq!(asked("move-b").await, Ok(false));
    pair.nothing_arrived(&target).await;
}

#[derive(PartialEq)]
enum Interrupt {
    BeforeWork,
    ChangedPairing,
    Deleted,
    DeletedDuringRecovery,
    #[cfg(feature = "test-harness")]
    ConditionalDelete,
    AfterCopies,
}

async fn interrupted_job(point: Interrupt) {
    let copied = point == Interrupt::AfterCopies;
    let mut pair = Pair::moved().await;
    refuse(&pair.db, RESULT, "stopped before result");
    let stopped: &[_] = if copied { &[ARRIVAL, CLEANUP] } else { &[WORK] };
    for change in stopped {
        refuse(&pair.db, change, "stopped");
    }
    let mut profile = request("move-a");
    if point == Interrupt::DeletedDuringRecovery {
        profile.routines.clear();
        lifecycle::allow_mode(&pair, profile.permissions).await;
    }
    assert!(pair.send("pending", &profile).await.is_err());
    assert_eq!(count(&pair.db, "agent_arrival"), i64::from(copied));
    pair.states(&[("pending", "pending")]);
    assert!(pair.adopted("move-a").await.is_err());
    if point == Interrupt::Deleted {
        pair.delete_thread(&pair.target).await;
    }
    pair.source.take().unwrap().stop().await;
    pair.receiver.take().unwrap().stop().await;
    for change in stopped.iter().chain(&[RESULT]) {
        allow(&pair.db, change);
    }
    if point == Interrupt::ChangedPairing {
        let other =
            "UPDATE agent_transfer SET sender=json_set(sender, '$.paired', 1) WHERE job='pending'";
        pair.db.execute_batch(other).unwrap();
    }
    let (_service, host) = match point {
        Interrupt::DeletedDuringRecovery => {
            let started = lifecycle::pause_origin_check(&pair.there).await;
            lifecycle::delete_during_check(&pair, &started.1).await;
            started
        }
        #[cfg(feature = "test-harness")]
        Interrupt::ConditionalDelete => disconnected::recover_after_delete(&pair).await,
        _ => start_service(&pair.there).await,
    };
    pair.settled("pending").await;
    let kept = "agent_transfer WHERE job='pending' AND payload IS NOT NULL";
    assert_eq!(count(&pair.db, kept), 0);
    match point {
        Interrupt::ChangedPairing | Interrupt::Deleted | Interrupt::DeletedDuringRecovery => {
            pair.states(&[("pending", "failed")]);
            pair.nothing_arrived(&host).await;
        }
        _ => {
            pair.states(&[("pending", "succeeded")]);
            assert_eq!(titles(&host).await, ["Morning"]);
            assert_eq!(t3_tasks(&pair.there).await[0]["enabled"], false);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_completes_an_accepted_job_before_any_effect() {
    interrupted_job(Interrupt::BeforeWork).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_completes_a_job_that_was_cut_off_after_its_copies() {
    interrupted_job(Interrupt::AfterCopies).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_cannot_use_another_pairing_to_complete_a_job() {
    interrupted_job(Interrupt::ChangedPairing).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_settles_a_job_when_the_destination_was_deleted() {
    interrupted_job(Interrupt::Deleted).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_retry_after_a_lost_answer_uses_one_job() {
    for then_fails in [false, true] {
        let dir = tempdir::Dir::new();
        let (link, _, address) = answer_lost_once(dir.path(), then_fails).await;
        let mut source = link.a.1.clone();
        let _restarted;
        if then_fails {
            link.a.0.stop().await;
            point_at(dir.path(), &address);
            let (service, again) = start_service(&dir.path().join("a")).await;
            (_restarted, source) = (service, again);
        } else {
            point_at(dir.path(), &address);
        }
        left(&source).await;
        assert_eq!(count(&store(dir.path(), "b"), "agent_transfer"), 1);
        assert_eq!(titles(&link.b.1).await, ["Sent"]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn confirmed_cleanup_resets_the_sent_routines_before_a_changed_retry() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let source = &link.a.1;
    let (here, db) = (store(dir.path(), "a"), store(dir.path(), "b"));
    let add = async |title: &str| {
        let routine = every_hour(title, "Check the feeds.");
        source.agent_routine_add("news-bot", routine).await.unwrap();
    };
    add("Early").await;
    let notes = source.agents().await.unwrap()[0].memory.join("notes.md");
    std::fs::write(&notes, "news").unwrap();
    for change in [RESULT, WORK] {
        refuse(&db, change, "no outcome");
    }
    depart(&link, &thread).await;
    let told = async |what: &str, db: &rusqlite::Connection, rows: &str| {
        settle(what, async || (count(db, rows) == 1).then_some(())).await;
    };
    let waits = "thread_move WHERE state='waits' AND reason LIKE '%pending%'";
    told("the source recorded a pending reply", &here, waits).await;
    let mode =
        |value| std::fs::set_permissions(&notes, std::fs::Permissions::from_mode(value)).unwrap();
    mode(0o000);
    settle("the local retry failed", async || {
        move_failed(dir.path(), "news-bot").map(|_| ())
    })
    .await;
    mode(0o600);
    for change in [RESULT, WORK] {
        allow(&db, change);
    }
    let failed = "agent_transfer WHERE state='failed'";
    told("the rejected job has a terminal receipt", &db, failed).await;
    add("Later").await;
    link.a.0.stop().await;
    let home = dir.path().join("a");
    let (_service, source) = start_service(&home).await;
    left(&source).await;
    let kept = t3_tasks(&home).await;
    assert!(kept.iter().all(|task| task["enabled"] == false), "{kept:?}");
    let mut titles = titles(&link.b.1).await;
    titles.sort();
    assert_eq!(titles, ["Early", "Later"]);
    assert_eq!(count(&db, failed), 1);
    assert_eq!(count(&db, "agent_transfer WHERE state='succeeded'"), 1);
    assert_eq!(count(&db, "agent_transfer"), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn confirmed_cleanup_never_restores_an_older_send_after_a_second_refusal() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (here, there) = (store(dir.path(), "a"), store(dir.path(), "b"));
    here.execute_batch(
        "CREATE TRIGGER lose_refusal BEFORE UPDATE OF sent ON agent_profile
        WHEN OLD.sent IS NOT NULL AND NEW.sent IS NULL BEGIN SELECT RAISE(ABORT,'lost'); END;",
    )
    .unwrap();
    refuse(&there, WORK, "denied");
    depart(&link, &thread).await;
    let failed = || move_failed(dir.path(), "news-bot").map(|_| ());
    settle("the first refusal was lost", async || failed()).await;
    let marked = || count(&here, "agent_profile WHERE sent IS NOT NULL") == 1;
    assert!(marked());
    link.a.0.stop().await;
    here.execute_batch("DROP TRIGGER lose_refusal").unwrap();
    let home = dir.path().join("a");
    let (service, _source) = start_service(&home).await;
    settle("a new job was refused and cleaned up", async || {
        let refused = count(&there, "agent_transfer WHERE state='failed'") == 2;
        (refused && !marked()).then(failed).flatten()
    })
    .await;
    service.stop().await;
    allow(&there, WORK);
    let (_service, source) = start_service(&home).await;
    left(&source).await;
    assert_eq!(link.b.1.agents().await.unwrap().len(), 1);
}

fn evict_arrivals(db: &rusqlite::Connection, others: u32) {
    db.execute_batch(&format!(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<{others})
        INSERT INTO agent_arrived(thread,handoff) SELECT 'old-{others}-'||i,'past' FROM n;
        DELETE FROM agent_arrived WHERE rowid NOT IN
        (SELECT rowid FROM agent_arrived ORDER BY rowid DESC LIMIT 1000);"
    ))
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn refusals_stay_known_beside_other_handoffs_and_past_the_receipt_limit() {
    let pair = Pair::moved().await;
    let db = &pair.db;
    refuse(db, ARRIVAL, "refused");
    for handoff in ["one", "two", "one"] {
        assert!(pair.send(handoff, &request(handoff)).await.is_err());
    }
    allow(db, ARRIVAL);
    pair.nothing_arrived(&pair.target).await;
    evict_arrivals(db, 999);
    assert_eq!(pair.adopted("asked-early").await, Ok(false));
    evict_arrivals(db, 1);
    let known = async || {
        for handoff in ["two", "one", "asked-early"] {
            assert_eq!(pair.adopted(handoff).await, Ok(false), "{handoff}");
        }
        assert!(pair.adopted("unknown").await.is_err());
    };
    known().await;
    pair.unfinished("uncertain", "three").await;
    known().await;
    assert_eq!(count(db, "agent_arrival"), 1);
    assert_eq!(pair.adopted("three").await, Ok(false));
    assert_eq!(count(db, "agent_arrival"), 0);
    pair.send("fresh", &request("one")).await.unwrap();
    assert_eq!(titles(&pair.target).await, ["Morning"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_success_stays_known_beside_an_unfinished_handoff_even_without_its_receipt() {
    for evicted in [true, false] {
        let pair = Pair::moved().await;
        let target = &pair.target;
        let original = request("move-a");
        pair.send("original", &original).await.unwrap();
        target.agent_remove("news-bot").await.unwrap();
        if evicted {
            evict_arrivals(&pair.db, 1000);
        }
        let receipt = "agent_arrived WHERE handoff='move-a'";
        assert_eq!(count(&pair.db, receipt), i64::from(!evicted));
        pair.unfinished("uncertain", "move-b").await;
        pair.send("original", &original).await.unwrap();
        pair.unrecorded("altered", &altered("move-a")).await;
        assert_eq!(pair.adopted("move-a").await, Ok(true));
        assert_eq!(count(&pair.db, "agent_arrival"), 1);
        assert!(target.agents().await.unwrap().is_empty());
        pair.states(&[("uncertain", "unconfirmed")]);
        for _ in 0..2 {
            assert_eq!(pair.adopted("move-a").await, Ok(true));
            assert_eq!(pair.adopted("move-b").await, Ok(false));
        }
        pair.states(&[("uncertain", "failed")]);
        pair.send("recovered", &request("move-b")).await.unwrap();
        assert_eq!(titles(target).await, ["Morning"]);
        assert_eq!(t3_tasks(&pair.there).await.len(), 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_that_was_answered_as_not_here_is_never_taken_later() {
    let pair = Pair::moved().await;
    for job in ["late", "later"] {
        let asked = pair.sender.agent_adopted(&pair.thread, "move-a", job).await;
        assert_eq!(asked, Ok(false));
    }
    for job in ["late", "later"] {
        let late = pair.send(job, &request("move-a")).await;
        assert_refused(late, "The transfer failed.");
    }
    pair.nothing_arrived(&pair.target).await;
    pair.send("next", &request("move-a")).await.unwrap();
    assert_eq!(titles(&pair.target).await, ["Morning"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_old_success_sent_again_changes_neither_the_current_agent_nor_its_own_move() {
    let pair = Pair::moved().await;
    let (db, target) = (&pair.db, &pair.target);
    let first = request("move-a");
    pair.send("original", &first).await.unwrap();
    target.agent_remove("news-bot").await.unwrap();
    let mut second = request("move-b");
    second.routines[0]["title"] = json!("Evening");
    pair.send("current", &second).await.unwrap();
    settle("the current profile has started", async || {
        (count(db, "agent_arrival") == 0).then_some(())
    })
    .await;
    let before = t3_tasks(&pair.there).await;
    db.execute(
        "INSERT INTO thread_move(thread,handoff,environment,label,arrived_as,state,reason)
        VALUES (?1,'outbound','missing','Elsewhere','next','failed','waiting for operator')",
        [&pair.thread],
    )
    .unwrap();
    db.execute_batch(
        "CREATE TABLE outbound_attempt(state TEXT);
        CREATE TRIGGER observe_retry AFTER INSERT ON thread_move
        BEGIN INSERT INTO outbound_attempt VALUES(NEW.state); END;",
    )
    .unwrap();
    for job in ["original", "explicit-retry", "explicit-retry"] {
        pair.send(job, &first).await.unwrap();
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(count(db, "outbound_attempt"), 0);
    let waiting = "thread_move WHERE reason='waiting for operator'";
    assert_eq!(count(db, waiting), 1);
    assert_eq!(recorded(db, "explicit-retry"), None);
    assert_eq!(titles(target).await, ["Evening"]);
    assert_eq!(t3_tasks(&pair.there).await, before);
}
