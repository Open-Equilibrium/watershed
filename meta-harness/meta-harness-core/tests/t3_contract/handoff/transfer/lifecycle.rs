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

pub(super) async fn delete_during_check(pair: &Pair, host: &remote::Host) {
    settle("the receiver checks the origin", async || {
        let checking = pair.there.join("wait-for-delete.checking");
        checking.exists().then_some(())
    })
    .await;
    pair.delete_thread(host).await;
    std::fs::write(pair.there.join("wait-for-delete.done"), []).unwrap();
}

pub(super) async fn allow_mode(pair: &Pair, mode: Permissions) {
    let project = pair.target.project(&pair.repo).await.unwrap();
    let thread = project.open(&pair.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    thread.set_permissions(mode).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn deletion_while_checking_origin_prevents_admission() {
    let mut pair = Pair::moved().await;
    let profile = news_carry();
    allow_mode(&pair, profile.permissions).await;
    pair.receiver.take().unwrap().stop().await;
    let (_service, target) = pause_origin_check(&pair.there).await;
    pair.sender = linked_as(&pair.dir.path().join("a")).await;
    let delete = delete_during_check(&pair, &target);
    let (answer, ()) = tokio::join!(pair.send("late", &profile), delete);
    assert_refused(answer, "not listed");
    assert_eq!(recorded(&pair.db, "late"), None);
    assert!(target.agents().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn deletion_while_checking_origin_prevents_recovery_commit() {
    interrupted_job(Interrupt::DeletedDuringRecovery).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn removal_rolls_back_with_an_unfinished_introduction() {
    let pair = Pair::moved().await;
    let (db, target) = (&pair.db, &pair.target);
    refuse(db, CLEANUP, "interrupted");
    pair.send("original", &news_carry()).await.unwrap();
    let before = target.agents().await.unwrap();
    assert_eq!(before.len(), 1);
    assert_refused(target.agent_remove("news-bot").await, "interrupted");
    assert_eq!(target.agents().await.unwrap(), before);
    let kept = format!("agent_thread WHERE thread='{}'", pair.thread);
    assert_eq!(count(db, &kept), 1);
    assert_eq!(count(db, "agent_arrived"), 0);
    allow(db, CLEANUP);
    target.agent_remove("news-bot").await.unwrap();
    assert_eq!(pair.adopted(&news_carry().handoff).await, Ok(true));
    pair.send("replacement", &request("move-b")).await.unwrap();
    assert_ne!(target.agents().await.unwrap()[0].id, before[0].id);
}

#[cfg(feature = "test-harness")]
#[tokio::test(flavor = "multi_thread")]
async fn disconnected_cleanup_cannot_remove_a_retried_profiles_memory() {
    use meta_harness_core::harness::{mutation, within};
    let pair = Pair::moved().await;
    let (db, target) = (&pair.db, &pair.target);
    keep_arrivals(db);
    pair.send("original", &request("move-a")).await.unwrap();
    let original = target.agents().await.unwrap().remove(0);
    cut_off(target, db).await;
    let (validated, resume) = mutation::hold(&original.memory.to_string_lossy());
    let (going, source) = (pair.thread.clone(), pair.dir.path().join("a"));
    tokio::task::spawn_blocking(move || {
        let client = tokio::runtime::Runtime::new().unwrap();
        let inquiry = client.block_on(linked_as(&source));
        let answer =
            client.spawn(async move { inquiry.agent_adopted(&going, "move-a", "asked").await });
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
    let retry = pair.send("retry", &next);
    tokio::pin!(retry);
    let early = tokio::time::timeout(Duration::from_secs(5), &mut retry).await;
    resume.send(()).unwrap();
    settle("the old deletion ended", async || {
        (!original.memory.exists()).then_some(())
    })
    .await;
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
    assert_eq!(pair.adopted("move-a").await, Ok(true));
    pair.states(&[("retry", "succeeded")]);
}
