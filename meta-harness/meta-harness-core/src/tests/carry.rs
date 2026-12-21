use super::fake_t3::{Fake, chunk, ok};
use super::thread::{attach, projection};
use crate::handoff::Handoff;
use crate::service::carry::{Settled, settle};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn snapshot(sequence: u64, handoff: Value) -> Value {
    let mut projection = projection(json!({}));
    projection["thread"]["handoff"] = handoff;
    json!({"kind": "snapshot", "snapshotSequence": sequence, "projection": projection})
}

fn handoff(state: &str, id: &str) -> Value {
    json!({"state": state, "handoffId": id, "environmentId": "env-b", "label": "B",
        "threadId": "thread:import:2", "lastError": "refused"})
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_started_after_a_failed_one_is_not_ended_by_that_failure() {
    let snapshots = [
        snapshot(1, handoff("failed", "earlier")),
        snapshot(9, handoff("departed", "retry")),
    ];
    let sent = AtomicUsize::new(0);
    let fake = Fake::start(move |tag, _, id| match tag {
        "orchestration.subscribeThread" => {
            let n = sent.fetch_add(1, Ordering::SeqCst).min(1);
            vec![chunk(id, vec![snapshots[n].clone()])]
        }
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let thread = attach(&fake).await;
    let seed: Handoff = serde_json::from_value(handoff("pending", "retry")).unwrap();
    let watch = tokio::spawn({
        let thread = thread.clone();
        async move { settle(&thread, &seed, false).await }
    });
    super::until("the handoff".to_owned(), || {
        thread.snapshot().handoff.is_some()
    })
    .await;
    fake.drop_connection();
    let outcome = tokio::time::timeout(Duration::from_secs(30), watch).await;
    let outcome = outcome.unwrap().unwrap().unwrap();
    assert!(matches!(outcome, Settled::Departed(ref id) if id == "thread:import:2"));
}
