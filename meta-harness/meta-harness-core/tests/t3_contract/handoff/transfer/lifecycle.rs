use super::*;

pub(super) async fn pause_origin_check(home: &Path) -> (Service, remote::Host) {
    use std::os::unix::fs::PermissionsExt;
    let mut config = service_config(home);
    config.t3 = home.join("wait-for-delete");
    let script = r#"#!/bin/sh
[ "$1" = serve ] && touch "$0.serving"
if [ "$1 $2 $3" = "auth session list" ] && [ -f "$0.serving" ]; then
    touch "$0.checking"
    until [ -f "$0.done" ]; do sleep 0.02; done
fi
exec "$META_HARNESS_T3" "$@"
"#;
    std::fs::write(&config.t3, script).unwrap();
    std::fs::set_permissions(&config.t3, std::fs::Permissions::from_mode(0o700)).unwrap();
    start_with(config, home).await
}

pub(super) async fn delete_during_check(
    home: &Path,
    host: &remote::Host,
    root: &Path,
    thread: &str,
) {
    settle("the receiver checks the origin", async || {
        home.join("wait-for-delete.checking").exists().then_some(())
    })
    .await;
    let project = host.project(root).await.unwrap();
    let item = project
        .threads()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.id == thread)
        .unwrap();
    project.delete(&item, false).await.unwrap();
    std::fs::write(home.join("wait-for-delete.done"), []).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn deletion_while_checking_origin_prevents_admission() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let profile = news_carry();
    let project = link.b.1.project(&b).await.unwrap();
    let handle = project.open(&thread).await.unwrap();
    wait(&handle, completed(1)).await;
    handle.set_permissions(profile.permissions).await.unwrap();
    link.b.0.stop().await;
    let there = dir.path().join("b");
    let (_service, target) = pause_origin_check(&there).await;
    let sender = linked_as(&dir.path().join("a")).await;
    let send = sender.transfer_agent(&thread, "late", &profile);
    let delete = delete_during_check(&there, &target, &b, &thread);
    let (answer, ()) = tokio::join!(send, delete);
    assert_refused(answer, "not listed");
    assert_eq!(
        target
            .automation_transfer_status(&thread, "late")
            .await
            .unwrap(),
        None
    );
    assert!(target.agents().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn deletion_while_checking_origin_prevents_recovery_commit() {
    interrupted_job(Interrupt::DeletedDuringRecovery).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn removal_rolls_back_with_an_unfinished_introduction() {
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let sender = linked_as(&dir.path().join("a")).await;
    let target = &link.b.1;
    let db = store(dir.path(), "b");
    db.execute_batch(
        "CREATE TRIGGER interrupt BEFORE DELETE ON agent_arrival
        BEGIN SELECT RAISE(ABORT,'interrupted'); END;",
    )
    .unwrap();
    let mut profile = news_carry();
    sender
        .transfer_agent(&thread, "original", &profile)
        .await
        .unwrap();
    let before = target.agents().await.unwrap();
    assert_eq!(before.len(), 1);
    assert_refused(target.agent_remove("news-bot").await, "interrupted");
    assert_eq!(target.agents().await.unwrap(), before);
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM agent_thread WHERE thread=?1",
            [&thread],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM agent_arrived", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    db.execute_batch("DROP TRIGGER interrupt").unwrap();
    target.agent_remove("news-bot").await.unwrap();
    let here = adopted(&sender, &thread, &profile.handoff).await;
    assert_eq!(here, Ok(true));
    profile.handoff = "move-b".into();
    sender
        .transfer_agent(&thread, "replacement", &profile)
        .await
        .unwrap();
    assert_ne!(target.agents().await.unwrap()[0].id, before[0].id);
}

#[cfg(feature = "test-harness")]
#[tokio::test(flavor = "multi_thread")]
async fn disconnected_cleanup_cannot_remove_a_retried_profiles_memory() {
    use meta_harness_core::harness::{removal, within};
    let dir = tempdir::Dir::new();
    let (a, b, link) = linked_repos(dir.path()).await;
    let thread = moved_from_a(&link, &a, &b).await;
    let source = dir.path().join("a");
    let sender = linked_as(&source).await;
    let target = &link.b.1;
    let db = store(dir.path(), "b");
    keep_arrivals(&db);
    sender
        .transfer_agent(&thread, "original", &request())
        .await
        .unwrap();
    let original = target.agents().await.unwrap().remove(0);
    cut_off(target, &db).await;
    let (validated, resume, done) = removal::pause(original.memory.clone());
    let going = thread.clone();
    tokio::task::spawn_blocking(move || {
        let client = tokio::runtime::Runtime::new().unwrap();
        let inquiry = client.block_on(linked_as(&source));
        let answer = client.spawn(async move { adopted(&inquiry, &going, "move-a").await });
        client
            .block_on(within("cleanup validated the old memory", validated))
            .unwrap();
        assert!(!answer.is_finished());
        client.shutdown_background();
    })
    .await
    .unwrap();

    let instructions = "# news-bot\nUse the new instructions.";
    let mut next = carried(instructions);
    next.handoff = "move-a".into();
    let retry = sender.transfer_agent(&thread, "retry", &next);
    tokio::pin!(retry);
    let early = tokio::time::timeout(Duration::from_secs(5), &mut retry).await;
    resume.send(()).unwrap();
    within("the old deletion ended", done).await.unwrap();
    let outcome = match early {
        Ok(result) => result,
        Err(_) => within("the waiting retry completes", retry).await,
    };
    outcome.unwrap();
    let replacement = target.agents().await.unwrap().remove(0);
    assert_eq!(
        std::fs::read_to_string(replacement.memory.join("instructions.md"))
            .as_deref()
            .ok(),
        Some(instructions)
    );
    assert_ne!(replacement.id, original.id);
    assert_eq!(adopted(&sender, &thread, "move-a").await, Ok(true));
    assert_eq!(
        target
            .automation_transfer_status(&thread, "retry")
            .await
            .unwrap(),
        Some(Succeeded)
    );
}
