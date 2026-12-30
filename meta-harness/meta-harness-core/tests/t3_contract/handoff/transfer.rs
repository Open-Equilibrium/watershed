#[cfg(feature = "test-harness")]
mod disconnected;
mod lifecycle;

use super::*;
use meta_harness_core::AutomationTransferStatus::{Failed, Pending, Succeeded, Unconfirmed};

async fn adopted(sender: &remote::Host, thread: &str, handoff: &str) -> Result<bool, String> {
    let job = format!("asked-{handoff}");
    sender.agent_adopted(thread, handoff, &job).await
}

fn request() -> AgentCarry {
    let mut profile = news_carry();
    profile.handoff = "move-a".into();
    profile.routines = vec![routine_copy("Morning")];
    profile
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_is_scoped_to_its_origin_request_and_arrived_thread() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    let other = carrier(&link.b.1, &link.url_b).await;
    let target = link.b.1.clone().for_liquid();
    assert_eq!(
        target.automation_transfer_handoff(&thread).await.unwrap(),
        None
    );
    let mut first = request();
    let send = async |profile: &AgentCarry| sender.transfer_agent(&thread, "job-a", profile).await;
    send(&first).await.unwrap();
    let there = dir.path().join("b");
    let tasks = t3_tasks(&there).await;
    assert_eq!(tasks.len(), 1);
    send(&first).await.unwrap();
    first.routines[0]["title"] = json!("Another");
    assert!(send(&first).await.is_err());
    assert!(
        other
            .transfer_agent(&thread, "job-a", &first)
            .await
            .is_err()
    );
    assert!(
        other
            .automation_transfer_status(&thread, "job-a")
            .await
            .is_err()
    );
    assert_eq!(
        target
            .automation_transfer_status("wrong", "job-a")
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        target
            .automation_transfer_status(&thread, "missing")
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        target
            .automation_transfer_job(&thread, "another")
            .await
            .unwrap(),
        None
    );
    assert!(target.agent_routines("news-bot").await.unwrap().is_empty());
    assert!(
        target
            .agent_routine_remove(
                "news-bot",
                tasks[0]["id"].as_str().unwrap(),
                tasks[0]["createdAt"].as_str().unwrap(),
            )
            .await
            .is_err()
    );
    assert_eq!(t3_tasks(&there).await, tasks);
    link.b.0.stop().await;
    let (_service, target) = start_service(&there).await;
    let target = target.for_liquid();
    for _ in 0..2 {
        let movement = target
            .automation_transfer_handoff(&thread)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(movement, "move-a");
        let job = target
            .automation_transfer_job(&thread, &movement)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(job, "job-a");
        assert_eq!(
            target
                .automation_transfer_status(&thread, &job)
                .await
                .unwrap(),
            Some(Succeeded)
        );
    }
    assert_eq!(t3_tasks(&there).await, tasks);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_answer_is_discoverable_from_the_handoff_without_another_send() {
    let dir = tempdir::Dir::new();
    let (link, thread, _) = answer_lost_once(dir.path(), true).await;
    let snapshot = thread.snapshot().await.unwrap();
    let Some(Handoff::Departed {
        handoff_id,
        thread_id,
        ..
    }) = snapshot.handoff
    else {
        panic!("no handoff")
    };
    link.a.0.stop().await;
    let target = link.b.1.clone().for_liquid();
    let job = target
        .automation_transfer_job(&thread_id, &handoff_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        target
            .automation_transfer_status(&thread_id, &job)
            .await
            .unwrap(),
        Some(Succeeded)
    );
    assert_eq!(titles(&link.b.1).await, ["Sent"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_an_uncertain_job_never_discards_or_retries_it() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    let target = link.b.1.clone().for_liquid();
    let db = store(dir.path(), "b");
    db.execute_batch("CREATE TRIGGER refuse BEFORE INSERT ON agent_profile BEGIN SELECT RAISE(ABORT,'refused'); END;").unwrap();
    let mut profile = request();
    assert!(
        sender
            .transfer_agent(&thread, "one", &profile)
            .await
            .is_err()
    );
    assert_eq!(
        target
            .automation_transfer_status(&thread, "one")
            .await
            .unwrap(),
        Some(Failed)
    );
    db.execute_batch("DROP TRIGGER refuse").unwrap();
    profile.handoff = "move-b".into();
    left_unfinished(&db, &sender, &thread, "two", &profile).await;
    for _ in 0..2 {
        assert_eq!(
            target
                .automation_transfer_handoff(&thread)
                .await
                .unwrap()
                .as_deref(),
            Some("move-b")
        );
        assert_eq!(
            target
                .automation_transfer_job(&thread, "move-a")
                .await
                .unwrap()
                .as_deref(),
            Some("one")
        );
        assert_eq!(
            target
                .automation_transfer_status(&thread, "one")
                .await
                .unwrap(),
            Some(Failed)
        );
        assert_eq!(
            target
                .automation_transfer_status(&thread, "two")
                .await
                .unwrap(),
            Some(Unconfirmed)
        );
        assert!(
            sender
                .transfer_agent(&thread, "two", &profile)
                .await
                .is_err()
        );
    }
    assert_eq!(count(&db, "agent_arrival"), 1);
    assert!(link.b.1.agents().await.unwrap().is_empty());
}

async fn left_unfinished(
    db: &rusqlite::Connection,
    sender: &remote::Host,
    thread: &str,
    job: &str,
    profile: &AgentCarry,
) {
    let refused = [ARRIVAL, "DELETE ON agent_arrival"];
    for change in refused {
        refuse(db, change, "lost");
    }
    let sent = sender.transfer_agent(thread, job, profile).await;
    assert_refused(sent, "lost");
    for change in refused {
        allow(db, change);
    }
}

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
    let copied = matches!(point, Interrupt::AfterCopies);
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    let target = link.b.1.clone().for_liquid();
    let db = store(dir.path(), "b");
    db.execute_batch(
        "CREATE TRIGGER stop_result BEFORE UPDATE ON agent_transfer
         BEGIN SELECT RAISE(ABORT,'stopped before result'); END;",
    )
    .unwrap();
    let stopped: &[_] = match copied {
        true => &[ARRIVAL, "DELETE ON agent_arrival"],
        false => &["INSERT ON agent_arrival"],
    };
    for change in stopped {
        refuse(&db, change, "stopped");
    }
    let mut profile = request();
    if matches!(point, Interrupt::DeletedDuringRecovery) {
        profile.routines.clear();
        let project = link.b.1.project(&b).await.unwrap();
        let handle = project.open(&thread).await.unwrap();
        wait(&handle, completed(1)).await;
        handle.set_permissions(profile.permissions).await.unwrap();
    }
    assert!(
        sender
            .transfer_agent(&thread, "pending", &profile)
            .await
            .is_err()
    );
    let there = dir.path().join("b");
    assert_eq!(count(&db, "agent_arrival"), i64::from(copied));
    assert_eq!(
        target
            .automation_transfer_status(&thread, "pending")
            .await
            .unwrap(),
        Some(Pending)
    );
    assert!(adopted(&sender, &thread, "move-a").await.is_err());
    if matches!(point, Interrupt::Deleted) {
        let project = link.b.1.project(&b).await.unwrap();
        let item = project
            .threads()
            .await
            .unwrap()
            .into_iter()
            .find(|t| t.id == thread)
            .unwrap();
        project.delete(&item, false).await.unwrap();
    }
    link.a.0.stop().await;
    link.b.0.stop().await;
    db.execute_batch("DROP TRIGGER stop_result").unwrap();
    for change in stopped {
        allow(&db, change);
    }
    let state = match point {
        Interrupt::ChangedPairing => {
            db.execute(
                "UPDATE agent_transfer SET paired=paired+1 WHERE job='pending'",
                [],
            )
            .unwrap();
            Failed
        }
        Interrupt::Deleted | Interrupt::DeletedDuringRecovery => Failed,
        Interrupt::BeforeWork | Interrupt::AfterCopies => Succeeded,
        #[cfg(feature = "test-harness")]
        Interrupt::ConditionalDelete => Succeeded,
    };
    let (_service, host) = match point {
        Interrupt::DeletedDuringRecovery => {
            let pair = lifecycle::pause_origin_check(&there).await;
            lifecycle::delete_during_check(&there, &pair.1, &b, &thread).await;
            pair
        }
        #[cfg(feature = "test-harness")]
        Interrupt::ConditionalDelete => {
            disconnected::recover_after_delete(&there, &b, &thread).await
        }
        _ => start_service(&there).await,
    };
    settle("the receiver reconciles without the source", async || {
        let value: String = db
            .query_row(
                "SELECT state FROM agent_transfer WHERE job='pending'",
                [],
                |row| row.get(0),
            )
            .ok()?;
        (value != "pending").then_some(())
    })
    .await;
    assert_eq!(
        host.automation_transfer_status(&thread, "pending")
            .await
            .unwrap(),
        Some(state)
    );
    let cleared: bool = db
        .query_row(
            "SELECT payload IS NULL FROM agent_transfer WHERE job='pending'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(cleared);
    if state == Succeeded {
        assert_eq!(titles(&host).await, ["Morning"]);
        assert_eq!(t3_tasks(&there).await[0]["enabled"], false);
    } else {
        assert!(t3_tasks(&there).await.is_empty());
        assert!(host.agents().await.unwrap().is_empty());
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
async fn a_retry_after_a_lost_ack_uses_one_job() {
    let dir = tempdir::Dir::new();
    let (link, _, address) = answer_lost_once(dir.path(), false).await;
    point_at(dir.path(), &address);
    left(&link.a.1).await;
    let count: i64 = store(dir.path(), "b")
        .query_row("SELECT count(*) FROM agent_transfer", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
    assert_eq!(titles(&link.b.1).await, ["Sent"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn refusing_job_storage_prevents_all_adoption_effects() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    store(dir.path(), "b").execute_batch("CREATE TRIGGER refuse BEFORE INSERT ON agent_transfer BEGIN SELECT RAISE(ABORT,'refused'); END;").unwrap();
    assert!(
        sender
            .transfer_agent(&thread, "denied", &request())
            .await
            .is_err()
    );
    assert_eq!(
        link.b
            .1
            .automation_transfer_status(&thread, "denied")
            .await
            .unwrap(),
        None
    );
    assert!(link.b.1.agents().await.unwrap().is_empty());
    assert!(t3_tasks(&dir.path().join("b")).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn review_lost_answer_then_local_failure_still_reuses_the_original_job() {
    let dir = tempdir::Dir::new();
    let (link, _, address) = answer_lost_once(dir.path(), true).await;
    link.a.0.stop().await;
    point_at(dir.path(), &address);
    let (_service, source) = start_service(&dir.path().join("a")).await;
    left(&source).await;
    let count: i64 = store(dir.path(), "b")
        .query_row("SELECT count(*) FROM agent_transfer", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
    assert_eq!(titles(&link.b.1).await, ["Sent"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn review_old_handoff_receipt_cannot_confirm_a_different_job_request() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    let mut profile = request();
    sender
        .transfer_agent(&thread, "original", &profile)
        .await
        .unwrap();
    profile.routines.push(routine_copy("Evening"));
    assert!(
        sender
            .transfer_agent(&thread, "different", &profile)
            .await
            .is_err()
    );
    assert_eq!(
        link.b
            .1
            .automation_transfer_status(&thread, "different")
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        link.b
            .1
            .automation_transfer_job(&thread, "move-a")
            .await
            .unwrap()
            .as_deref(),
        Some("original")
    );
    assert_eq!(titles(&link.b.1).await, ["Morning"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn review_result_write_retries_without_restarting_or_repeating_effects() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    let db = store(dir.path(), "b");
    db.execute_batch("CREATE TRIGGER stop_result BEFORE UPDATE ON agent_transfer BEGIN SELECT RAISE(ABORT,'no outcome'); END;
        CREATE TRIGGER stop_work BEFORE INSERT ON agent_arrival BEGIN SELECT RAISE(ABORT,'no work'); END;").unwrap();
    let error = sender
        .transfer_agent(&thread, "transient", &request())
        .await
        .unwrap_err();
    db.execute_batch("DROP TRIGGER stop_work; DROP TRIGGER stop_result;")
        .unwrap();
    settle("only the outcome is retried", async || {
        let state: String = db
            .query_row(
                "SELECT state FROM agent_transfer WHERE job='transient'",
                [],
                |row| row.get(0),
            )
            .ok()?;
        (state != "pending").then_some(())
    })
    .await;
    assert!(error.contains("pending"));
    assert_eq!(
        link.b
            .1
            .automation_transfer_status(&thread, "transient")
            .await
            .unwrap(),
        Some(Failed)
    );
    assert!(link.b.1.agents().await.unwrap().is_empty());
    assert!(t3_tasks(&dir.path().join("b")).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn review_restart_settles_a_job_when_the_destination_was_deleted() {
    interrupted_job(Interrupt::Deleted).await;
}

async fn retry_after_confirmed_cleanup(add_routine: bool) {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let source = &link.a.1;
    let db = store(dir.path(), "b");
    let here = store(dir.path(), "a");
    source
        .agent_routine_add("news-bot", every_hour("Early", "Check the feeds."))
        .await
        .unwrap();
    let notes = source.agents().await.unwrap()[0].memory.join("notes.md");
    std::fs::write(&notes, "news").unwrap();
    db.execute_batch("CREATE TRIGGER stop_result BEFORE UPDATE ON agent_transfer BEGIN SELECT RAISE(ABORT,'no outcome'); END;
        CREATE TRIGGER stop_work BEFORE INSERT ON agent_arrival BEGIN SELECT RAISE(ABORT,'no work'); END;").unwrap();
    depart(&link, &thread).await;
    settle("the source recorded a pending reply", async || {
        let waiting: bool = here
            .query_row(
                "SELECT state='waits' AND reason LIKE '%pending%' FROM thread_move",
                [],
                |row| row.get(0),
            )
            .ok()?;
        waiting.then_some(())
    })
    .await;
    let mode =
        |value| std::fs::set_permissions(&notes, std::fs::Permissions::from_mode(value)).unwrap();
    mode(0o000);
    settle("the local retry failed", async || {
        move_failed(dir.path(), "news-bot").map(|_| ())
    })
    .await;
    mode(0o600);
    db.execute_batch("DROP TRIGGER stop_result; DROP TRIGGER stop_work;")
        .unwrap();
    settle("the rejected job has a terminal receipt", async || {
        let failed: bool = db
            .query_row("SELECT state='failed' FROM agent_transfer", [], |row| {
                row.get(0)
            })
            .ok()?;
        failed.then_some(())
    })
    .await;
    if add_routine {
        source
            .agent_routine_add("news-bot", every_hour("Later", "Check the feeds."))
            .await
            .unwrap();
    }
    link.a.0.stop().await;
    let home = dir.path().join("a");
    let (_service, source) = start_service(&home).await;
    left(&source).await;
    let kept = t3_tasks(&home).await;
    assert!(kept.iter().all(|task| task["enabled"] == false), "{kept:?}");
    let titles = titles(&link.b.1).await;
    assert_eq!(titles.len(), if add_routine { 2 } else { 1 });
    assert!(titles.iter().any(|title| title == "Early"));
    assert_eq!(titles.iter().any(|title| title == "Later"), add_routine);
    let outcomes: (i64, i64, i64) = db
        .query_row(
            "SELECT count(*),sum(state='failed'),sum(state='succeeded') FROM agent_transfer",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(outcomes, (2, 1, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn confirmed_cleanup_allows_an_unchanged_retry_after_a_pending_answer() {
    retry_after_confirmed_cleanup(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn confirmed_cleanup_resets_the_sent_routines_before_a_changed_retry() {
    retry_after_confirmed_cleanup(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn confirmed_cleanup_never_restores_an_older_send_after_a_second_refusal() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let here = store(dir.path(), "a");
    let there = store(dir.path(), "b");
    here.execute_batch(
        "CREATE TRIGGER lose_refusal BEFORE UPDATE OF sent ON agent_profile
        WHEN OLD.sent IS NOT NULL AND NEW.sent IS NULL BEGIN SELECT RAISE(ABORT,'lost'); END;",
    )
    .unwrap();
    there.execute_batch("CREATE TRIGGER deny BEFORE INSERT ON agent_arrival BEGIN SELECT RAISE(ABORT,'denied'); END;").unwrap();
    depart(&link, &thread).await;
    settle("the first refusal was lost", async || {
        move_failed(dir.path(), "news-bot").map(|_| ())
    })
    .await;
    let marked = || {
        here.query_row("SELECT sent IS NOT NULL FROM agent_profile", [], |row| {
            row.get::<_, bool>(0)
        })
        .unwrap()
    };
    assert!(marked());
    link.a.0.stop().await;
    here.execute_batch("DROP TRIGGER lose_refusal").unwrap();
    let home = dir.path().join("a");
    let (service, _source) = start_service(&home).await;
    settle(
        "a new job was refused and its cleanup confirmed",
        async || {
            let failures: i64 = there
                .query_row(
                    "SELECT count(*) FROM agent_transfer WHERE state='failed'",
                    [],
                    |row| row.get(0),
                )
                .ok()?;
            (failures == 2 && !marked() && move_failed(dir.path(), "news-bot").is_some())
                .then_some(())
        },
    )
    .await;
    service.stop().await;
    there.execute_batch("DROP TRIGGER deny").unwrap();
    let (_service, source) = start_service(&home).await;
    left(&source).await;
    assert_eq!(link.b.1.agents().await.unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn recovery_distinguishes_confirmed_cleanup_from_unknown_handoffs_at_the_receipt_limit() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    let db = store(dir.path(), "b");
    db.execute_batch("CREATE TRIGGER refuse BEFORE INSERT ON agent_profile BEGIN SELECT RAISE(ABORT,'refused'); END;
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<999)
        INSERT INTO agent_arrived(thread,handoff) SELECT 'old-'||i,'past' FROM n;").unwrap();
    assert!(
        sender
            .transfer_agent(&thread, "failed", &request())
            .await
            .is_err()
    );
    assert!(t3_tasks(&dir.path().join("b")).await.is_empty());
    let mut known = Vec::new();
    for count in 999..=1001 {
        if count > 999 {
            db.execute(
                "INSERT INTO agent_arrived(thread,handoff) VALUES (?1,'past')",
                [format!("old-{count}")],
            )
            .unwrap();
        }
        let unknown = adopted(&sender, &thread, &format!("unknown-{count}")).await;
        if count < 1000 {
            assert_eq!(unknown, Ok(false));
        } else {
            assert!(unknown.is_err());
        }
        known.push(adopted(&sender, &thread, "move-a").await);
    }
    assert_eq!(known, vec![Ok(false); 3]);
    assert_eq!(adopted(&sender, &thread, "unknown-999").await, Ok(false));
    db.execute_batch("DROP TRIGGER refuse").unwrap();
    sender
        .transfer_agent(&thread, "fresh", &request())
        .await
        .unwrap();
    assert_eq!(titles(&link.b.1).await, ["Morning"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn recovery_keeps_success_after_eviction_without_reopening_the_handoff() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    sender
        .transfer_agent(&thread, "original", &request())
        .await
        .unwrap();
    link.b.1.agent_remove("news-bot").await.unwrap();
    let db = store(dir.path(), "b");
    evict_arrivals(&db);
    assert_eq!(adopted(&sender, &thread, "move-a").await, Ok(true));
    let mut other = request();
    other.routines.push(routine_copy("Evening"));
    assert!(
        sender
            .transfer_agent(&thread, "divergent", &other)
            .await
            .is_err()
    );
    assert!(link.b.1.agents().await.unwrap().is_empty());
}

fn evict_arrivals(db: &rusqlite::Connection) {
    db.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<1000)
        INSERT INTO agent_arrived(thread,handoff) SELECT 'old-'||i,'past' FROM n;
        DELETE FROM agent_arrived WHERE rowid NOT IN
        (SELECT rowid FROM agent_arrived ORDER BY rowid DESC LIMIT 1000);",
    )
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn scoped_success_and_replay_survive_another_unfinished_handoff() {
    after_success(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scoped_retained_receipt_does_not_block_independent_cleanup() {
    after_success(false).await;
}

async fn after_success(evict: bool) {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    let target = &link.b.1;
    let db = store(dir.path(), "b");
    let original = request();
    sender
        .transfer_agent(&thread, "original", &original)
        .await
        .unwrap();
    target.agent_remove("news-bot").await.unwrap();
    if evict {
        evict_arrivals(&db);
    }
    let remembered: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_arrived WHERE thread=?1 AND handoff='move-a')",
            [&thread],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(remembered, !evict);
    let mut next = request();
    next.handoff = "move-b".into();
    left_unfinished(&db, &sender, &thread, "uncertain", &next).await;
    sender
        .transfer_agent(&thread, "original", &original)
        .await
        .unwrap();
    let received = adopted(&sender, &thread, "move-a").await;
    let mut divergent = original.clone();
    divergent.routines.push(routine_copy("Evening"));
    assert!(
        sender
            .transfer_agent(&thread, "altered", &divergent)
            .await
            .is_err()
    );
    assert_eq!(
        target
            .automation_transfer_status(&thread, "altered")
            .await
            .unwrap(),
        None
    );
    assert_eq!(received, Ok(true));
    assert_eq!(
        target
            .automation_transfer_handoff(&thread)
            .await
            .unwrap()
            .as_deref(),
        Some("move-b")
    );
    assert_eq!(count(&db, "agent_arrival"), 1);
    assert!(target.agents().await.unwrap().is_empty());
    let uncertain = async || {
        target
            .automation_transfer_status(&thread, "uncertain")
            .await
    };
    assert_eq!(uncertain().await, Ok(Some(Unconfirmed)));
    for _ in 0..2 {
        assert_eq!(adopted(&sender, &thread, "move-a").await, Ok(true));
        assert_eq!(adopted(&sender, &thread, "move-b").await, Ok(false));
    }
    assert_eq!(uncertain().await, Ok(Some(Failed)));
    sender
        .transfer_agent(&thread, "recovered", &next)
        .await
        .unwrap();
    assert_eq!(titles(target).await, ["Morning"]);
    assert_eq!(t3_tasks(&dir.path().join("b")).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn scoped_failures_are_independent_of_later_handoffs_and_unfinished_work() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    let db = store(dir.path(), "b");
    evict_arrivals(&db);
    db.execute_batch("CREATE TRIGGER deny BEFORE INSERT ON agent_profile BEGIN SELECT RAISE(ABORT,'failed'); END;").unwrap();
    let mut profile = request();
    for handoff in ["one", "two", "one"] {
        profile.handoff = handoff.into();
        assert!(
            sender
                .transfer_agent(&thread, handoff, &profile)
                .await
                .is_err()
        );
    }
    db.execute_batch("DROP TRIGGER deny").unwrap();
    let receipt = async |id: &str| adopted(&sender, &thread, id).await;
    assert_eq!(receipt("two").await, Ok(false));
    assert_eq!(receipt("one").await, Ok(false));
    assert!(receipt("unknown").await.is_err());
    profile.handoff = "three".into();
    left_unfinished(&db, &sender, &thread, "uncertain", &profile).await;
    assert_eq!(receipt("one").await, Ok(false));
    assert_eq!(receipt("two").await, Ok(false));
    assert!(receipt("unknown").await.is_err());
    assert_eq!(count(&db, "agent_arrival"), 1);
    assert_eq!(receipt("three").await, Ok(false));
    assert_eq!(count(&db, "agent_arrival"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn scoped_foreign_handoff_cannot_inherit_or_discard_an_unfinished_arrival() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    let db = store(dir.path(), "b");
    let mut profile = request();
    left_unfinished(&db, &sender, &thread, "uncertain", &profile).await;
    profile.handoff = "other".into();
    assert!(adopted(&sender, &thread, "other").await.is_err());
    assert!(
        sender
            .transfer_agent(&thread, "foreign", &profile)
            .await
            .is_err()
    );
    assert_eq!(
        link.b
            .1
            .automation_transfer_status(&thread, "foreign")
            .await
            .unwrap(),
        None
    );
    assert_eq!(count(&db, "agent_arrival"), 1);
    assert!(link.b.1.agents().await.unwrap().is_empty());
    assert_eq!(adopted(&sender, &thread, "move-a").await, Ok(false));
}

#[tokio::test(flavor = "multi_thread")]
async fn boundary_invalid_handoffs_are_rejected_before_job_storage_or_effects() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    for (job, handoff) in [("empty", ""), ("blank", "  "), ("padded", " move-a ")] {
        let mut profile = request();
        profile.handoff = handoff.into();
        assert!(sender.transfer_agent(&thread, job, &profile).await.is_err());
        assert_eq!(
            link.b
                .1
                .automation_transfer_status(&thread, job)
                .await
                .unwrap(),
            None
        );
        assert!(adopted(&sender, &thread, handoff).await.is_err());
    }
    assert!(t3_tasks(&dir.path().join("b")).await.is_empty());
    assert!(link.b.1.agents().await.unwrap().is_empty());
    assert_eq!(
        link.b.1.automation_transfer_handoff(&thread).await.unwrap(),
        None
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn boundary_lost_negative_reply_survives_restart_and_a_different_unfinished_handoff() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    let db = store(dir.path(), "b");
    let mut profile = request();
    profile.handoff = "move-b".into();
    left_unfinished(&db, &sender, &thread, "uncertain", &profile).await;
    assert_eq!(adopted(&sender, &thread, "move-b").await, Ok(false));
    profile.handoff = "move-c".into();
    left_unfinished(&db, &sender, &thread, "newer", &profile).await;
    link.b.0.stop().await;
    let (_service, target) = start_service(&dir.path().join("b")).await;
    let sender = linked_as(&dir.path().join("a")).await;
    for _ in 0..2 {
        assert_eq!(adopted(&sender, &thread, "move-b").await, Ok(false));
        for (job, state) in [("uncertain", Failed), ("newer", Unconfirmed)] {
            let told = target.automation_transfer_status(&thread, job).await;
            assert_eq!(told, Ok(Some(state)), "{job}");
        }
    }
    assert_eq!(count(&db, "agent_arrival"), 1);
    assert_eq!(adopted(&sender, &thread, "move-c").await, Ok(false));
    assert!(target.agents().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_that_was_answered_as_not_here_is_never_taken_later() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    for job in ["late", "later"] {
        let asked = sender.agent_adopted(&thread, "move-a", job).await;
        assert_eq!(asked, Ok(false));
    }
    for job in ["late", "later"] {
        let late = sender.transfer_agent(&thread, job, &request()).await;
        assert_refused(late, "belongs to another request");
    }
    assert!(link.b.1.agents().await.unwrap().is_empty());
    assert!(t3_tasks(&dir.path().join("b")).await.is_empty());
    let next = sender.transfer_agent(&thread, "next", &request()).await;
    next.unwrap();
    assert_eq!(titles(&link.b.1).await, ["Morning"]);
}

async fn replay_old_success(check_outbound: bool) {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    let target = &link.b.1;
    let first = request();
    sender
        .transfer_agent(&thread, "original", &first)
        .await
        .unwrap();
    target.agent_remove("news-bot").await.unwrap();
    let mut second = request();
    second.handoff = "move-b".into();
    second.routines[0]["title"] = json!("Evening");
    sender
        .transfer_agent(&thread, "current", &second)
        .await
        .unwrap();
    let db = store(dir.path(), "b");
    settle("the current profile has started", async || {
        let open: bool = db
            .query_row("SELECT EXISTS(SELECT 1 FROM agent_arrival)", [], |r| {
                r.get(0)
            })
            .ok()?;
        (!open).then_some(())
    })
    .await;
    let before = t3_tasks(&dir.path().join("b")).await;
    if check_outbound {
        db.execute(
            "INSERT INTO thread_move(thread,handoff,environment,label,arrived_as,state,reason)
            VALUES (?1,'outbound','missing','Elsewhere','next','failed','waiting for operator')",
            [&thread],
        )
        .unwrap();
        db.execute_batch(
            "CREATE TABLE outbound_attempt(state TEXT);
            CREATE TRIGGER observe_retry AFTER INSERT ON thread_move
            BEGIN INSERT INTO outbound_attempt VALUES(NEW.state); END;",
        )
        .unwrap();
    }
    sender
        .transfer_agent(&thread, "original", &first)
        .await
        .unwrap();
    sender.adopt_agent(&thread, &first).await.unwrap();
    sender
        .transfer_agent(&thread, "explicit-retry", &first)
        .await
        .unwrap();
    sender
        .transfer_agent(&thread, "explicit-retry", &first)
        .await
        .unwrap();
    if check_outbound {
        let started = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            settle("a new outbound attempt", async || {
                let attempted: bool = db
                    .query_row("SELECT EXISTS(SELECT 1 FROM outbound_attempt)", [], |row| {
                        row.get(0)
                    })
                    .unwrap();
                attempted.then_some(())
            }),
        )
        .await;
        assert!(
            started.is_err(),
            "a historical acknowledgement retried the failed outbound move"
        );
        let reason: String = db
            .query_row(
                "SELECT reason FROM thread_move WHERE thread=?1",
                [&thread],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(reason, "waiting for operator");
    }
    assert_eq!(
        target
            .automation_transfer_handoff(&thread)
            .await
            .unwrap()
            .as_deref(),
        Some("move-b")
    );
    assert_eq!(
        target
            .automation_transfer_job(&thread, "move-b")
            .await
            .unwrap()
            .as_deref(),
        Some("current")
    );
    assert_eq!(
        target
            .automation_transfer_job(&thread, "move-a")
            .await
            .unwrap()
            .as_deref(),
        Some("original")
    );
    assert_eq!(
        target
            .automation_transfer_status(&thread, "explicit-retry")
            .await
            .unwrap(),
        Some(Succeeded)
    );
    assert!(
        sender
            .transfer_agent(&thread, "explicit-retry", &second)
            .await
            .is_err()
    );
    assert_eq!(titles(target).await, ["Evening"]);
    assert_eq!(t3_tasks(&dir.path().join("b")).await, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn replay_old_success_preserves_current_discovery() {
    replay_old_success(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn replay_old_success_cannot_retry_an_unrelated_failed_outbound_move() {
    replay_old_success(true).await;
}
