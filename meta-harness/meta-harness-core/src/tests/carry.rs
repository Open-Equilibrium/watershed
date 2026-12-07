use super::fake_t3::{Fake, chunk, ok};
use super::thread::{attach, projection};
use crate::Thread;
use crate::handoff::Handoff;
use crate::service::carry::{Settled, retry_until_resumed, settle};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const SUBSCRIBE: &str = "orchestration.subscribeThread";

fn snapshot(sequence: u64, handoff: Value) -> Value {
    let mut projection = projection(json!({}));
    projection["thread"]["handoff"] = handoff;
    json!({"kind": "snapshot", "snapshotSequence": sequence, "projection": projection})
}

fn pending(id: &str) -> Value {
    json!({"state": "pending", "handoffId": id, "environmentId": "env-b", "label": "B"})
}

fn seed(id: &str) -> Handoff {
    serde_json::from_value(pending(id)).unwrap()
}

fn departed(id: &str, thread: &str) -> Value {
    json!({"state": "departed", "handoffId": id, "environmentId": "env-b", "label": "B",
        "threadId": thread})
}

fn failed(id: &str) -> Value {
    json!({"state": "failed", "handoffId": id, "environmentId": "env-b", "label": "B",
        "lastError": "refused"})
}

async fn moving(snapshots: Vec<Value>) -> (Fake, Thread) {
    starting(snapshots, pending("mine")).await
}

async fn starting(snapshots: Vec<Value>, reply: Value) -> (Fake, Thread) {
    let sent = AtomicUsize::new(0);
    let fake = Fake::start(move |tag, _, id| match tag {
        SUBSCRIBE => {
            let n = sent.fetch_add(1, Ordering::SeqCst).min(snapshots.len() - 1);
            vec![chunk(id, vec![snapshots[n].clone()])]
        }
        "threadHandoff.start" => vec![ok(id, reply.clone())],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let thread = attach(&fake).await;
    (fake, thread)
}

async fn until_seen(thread: &Thread) {
    for _ in 0..500 {
        if thread.snapshot().handoff.is_some() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the thread never showed its handoff");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_still_pending_across_a_reconnect_settles_with_its_departure() {
    let (fake, thread) = moving(vec![
        snapshot(1, pending("mine")),
        snapshot(9, departed("mine", "thread:import:1")),
    ])
    .await;
    let watch = tokio::spawn({
        let thread = thread.clone();
        async move { settle(&thread, &seed("mine"), false).await }
    });
    until_seen(&thread).await;
    fake.drop_connection();

    let outcome = tokio::time::timeout(Duration::from_secs(30), watch)
        .await
        .expect("the move settles")
        .unwrap()
        .unwrap();
    assert!(
        matches!(outcome, Settled::Departed(ref id) if id == "thread:import:1"),
        "the reconnect ends the watch instead of its departure"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_started_after_a_failed_one_is_not_ended_by_that_failure() {
    let (fake, thread) = moving(vec![
        snapshot(1, failed("earlier")),
        snapshot(9, departed("retry", "thread:import:2")),
    ])
    .await;
    let watch = tokio::spawn({
        let thread = thread.clone();
        async move { settle(&thread, &seed("retry"), false).await }
    });
    until_seen(&thread).await;
    fake.drop_connection();

    let outcome = tokio::time::timeout(Duration::from_secs(30), watch)
        .await
        .expect("the retry settles")
        .unwrap()
        .unwrap();
    assert!(
        matches!(outcome, Settled::Departed(ref id) if id == "thread:import:2"),
        "the failure of the earlier move ended the retry's watch"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_that_arrives_before_the_snapshot_still_carries_a_move_that_departs_later() {
    let (fake, thread) = moving(vec![
        snapshot(1, Value::Null),
        snapshot(9, departed("mine", "thread:import:1")),
    ])
    .await;
    let started = thread.handoff_start("env-b", None).await.unwrap();
    let watch = tokio::spawn({
        let thread = thread.clone();
        async move { settle(&thread, &started, false).await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    fake.drop_connection();

    let outcome = tokio::time::timeout(Duration::from_secs(30), watch)
        .await
        .expect("the move settles")
        .unwrap()
        .unwrap();
    assert!(
        matches!(outcome, Settled::Departed(ref id) if id == "thread:import:1"),
        "the snapshot's lag ended the watch before the move departed"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_whose_reply_says_it_departed_carries_before_the_snapshot_shows_it() {
    let (_fake, thread) = starting(
        vec![snapshot(1, Value::Null)],
        departed("mine", "thread:import:1"),
    )
    .await;
    let started = thread.handoff_start("env-b", None).await.unwrap();
    let outcome = tokio::time::timeout(Duration::from_secs(10), settle(&thread, &started, false))
        .await
        .expect("the departed move settles")
        .unwrap();
    assert!(
        matches!(outcome, Settled::Departed(ref id) if id == "thread:import:1"),
        "the snapshot's lag ended the watch of a move that had departed"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_cancelled_before_its_first_sighting_ends_its_watch() {
    let (_fake, thread) = moving(vec![snapshot(1, Value::Null)]).await;
    let outcome = tokio::time::timeout(
        Duration::from_secs(10),
        settle(&thread, &seed("mine"), true),
    )
    .await
    .expect("the cancelled move ends its watch")
    .unwrap();
    assert!(matches!(outcome, Settled::Over));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resume_that_fails_while_t3_is_not_ready_is_retried_until_it_works() {
    let (_stop, mut stopping) = tokio::sync::watch::channel(false);
    let attempts = AtomicUsize::new(0);
    retry_until_resumed(&mut stopping, Duration::from_millis(1), || {
        let attempt = attempts.fetch_add(1, Ordering::SeqCst);
        async move {
            if attempt < 2 {
                Err("T3 is not ready".to_owned())
            } else {
                Ok(())
            }
        }
    })
    .await;
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resume_retry_ends_when_the_service_stops() {
    let (stop, mut stopping) = tokio::sync::watch::channel(false);
    stop.send(true).unwrap();
    let attempts = AtomicUsize::new(0);
    tokio::time::timeout(
        Duration::from_secs(10),
        retry_until_resumed(&mut stopping, Duration::from_secs(3600), || {
            attempts.fetch_add(1, Ordering::SeqCst);
            async { Err("T3 is not ready".to_owned()) }
        }),
    )
    .await
    .expect("the retry ends with the service");
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
}
