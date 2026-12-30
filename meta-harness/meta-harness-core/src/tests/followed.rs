use std::time::Duration;

use serde_json::json;

use super::fake_t3::{Fake, chunk, ok};
use super::thread::{SUBSCRIBE, projection};
use crate::service::followed::Followed;
use crate::thread::{Leaving, RESUME, Thread};

const ROOT: &str = "/repo";

async fn server() -> Fake {
    Fake::start(|tag, payload, id| {
        if tag != SUBSCRIBE {
            return vec![ok(id, json!({}))];
        }
        let mut state = projection(json!({}));
        state["thread"]["id"] = payload["threadId"].clone();
        let snapshot = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": state});
        vec![chunk(id, vec![snapshot])]
    })
    .await
}

#[tokio::test]
async fn only_lost_connections_keep_replay_and_only_for_five_minutes() {
    let fake = server().await;
    let client = fake.client().await;
    let followed = Followed::default();
    let mut threads = Vec::new();
    for at in 0..34 {
        let id = format!("thread-{at}");
        let thread = Thread::follow(client.clone(), id, ROOT.to_owned())
            .await
            .unwrap();
        threads.push(thread);
    }
    tokio::time::pause();
    let joined = followed.join();
    let tidy = tokio::spawn(followed.clone().tidy());
    for (at, open) in threads.into_iter().enumerate() {
        let id = open.id().to_owned();
        let leaving = Leaving::default();
        let (thread, watching) = followed
            .watch(ROOT, &id, leaving.clone(), async { Ok(open) })
            .await
            .unwrap();
        drop(thread.subscribe());
        assert!(thread.recorded().is_some());
        if at == 0 {
            leaving.on_purpose();
        }
        drop(watching);
        if at == 0 {
            super::until("replay discarded".to_owned(), || {
                thread.recorded().is_none()
            })
            .await;
        }
    }
    drop(joined);
    let held = followed.held();
    assert_eq!(held.len(), 32);
    assert_eq!(held[0].id(), "thread-2");
    assert_eq!(RESUME, Duration::from_secs(300));
    tokio::time::advance(RESUME - Duration::from_secs(1)).await;
    assert_eq!(followed.held().len(), 32);
    assert!(held.iter().all(|thread| thread.recorded().is_some()));
    tokio::time::advance(Duration::from_secs(1)).await;
    super::until("replay expires".to_owned(), || followed.held().is_empty()).await;
    assert!(held.iter().all(|thread| thread.recorded().is_none()));
    tidy.abort();
}

#[tokio::test]
async fn a_failed_open_or_an_ended_thread_makes_way_for_the_next_one() {
    let fake = server().await;
    let client = fake.client().await;
    let followed = Followed::default();
    let _client = followed.join();
    let failing = async { Err("T3 is away".to_owned()) };
    let failed = followed.thread(ROOT, "thread-0", failing).await;
    assert!(failed.is_err());
    let open = || Thread::follow(client.clone(), "thread-0".to_owned(), ROOT.to_owned());
    let ended = followed.thread(ROOT, "thread-0", open()).await.unwrap();
    fake.answer(ok(&fake.request_id(SUBSCRIBE), json!({})));
    super::until("the end of the thread".to_owned(), || ended.ended()).await;
    followed.keep(open().await.unwrap(), |_| ());
    let held = followed.held();
    assert_eq!((held.len(), held[0].ended()), (1, false));
}
