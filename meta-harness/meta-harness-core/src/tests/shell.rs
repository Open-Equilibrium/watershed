use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, ok};
use super::{until, within};
use crate::host::{fresh_shell, shell_snapshot, thread_changes};
use crate::t3::{Client, SHELL};

fn thread(id: &str, title: &str) -> Value {
    json!({"id": id, "title": title})
}

fn snapshot(threads: &[Value]) -> Value {
    json!({"kind": "snapshot", "snapshot": {
        "projects": [{"id": "p", "workspaceRoot": "/repo"}], "threads": threads}})
}

fn updated(thread: Value) -> Value {
    json!({"kind": "thread.updated", "location": "active", "thread": thread})
}

async fn listing(threads: Vec<Value>) -> (Fake, Arc<Mutex<Vec<Value>>>) {
    let there = Arc::new(Mutex::new(threads));
    let read = there.clone();
    let fake = Fake::start(move |tag, _, id| match tag {
        SHELL => vec![chunk(id, vec![snapshot(&read.lock().unwrap())])],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    (fake, there)
}

async fn titles(client: &Client) -> Vec<String> {
    let shell = shell_snapshot(client).await.unwrap();
    let threads = shell["snapshot"]["threads"].as_array().unwrap();
    let title = |thread: &Value| thread["title"].as_str().unwrap().to_owned();
    threads.iter().map(title).collect()
}

async fn shows(client: &Client, expected: &[&str]) {
    within("the threads", async {
        while titles(client).await != expected {
            tokio::task::yield_now().await;
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_snapshot_answers_every_read_while_t3_tells_what_changes() {
    let many: Vec<Value> = (0..300).map(|n| thread(&format!("t{n}"), "same")).collect();
    let (fake, _) = listing(many).await;
    let client = fake.client().await;
    let mut changes = thread_changes(&client).await.unwrap();
    for n in 0..5 {
        assert_eq!(titles(&client).await.len(), 300);
        client.call("server.getConfig", json!({})).await.unwrap();
        let title = format!("renamed {n}");
        fake.push(SHELL, vec![updated(thread("t7", &title))]);
        within("the change", async {
            while titles(&client).await[7] != title {
                changes.changed().await.unwrap();
            }
        })
        .await;
    }
    assert_eq!(fake.payloads(SHELL).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_after_an_own_write_shows_it_before_t3_tells_it() {
    let (fake, there) = listing(vec![thread("a", "old")]).await;
    let client = fake.client().await;
    let mut changes = thread_changes(&client).await.unwrap();
    assert_eq!(titles(&client).await, ["old"]);
    for (reads, title) in [(2, "first"), (3, "second")] {
        *there.lock().unwrap() = vec![thread("a", title)];
        client
            .dispatch(json!({"type": "thread.metadata.update"}))
            .await
            .unwrap();
        for _ in 0..3 {
            assert_eq!(titles(&client).await, [title]);
        }
        assert_eq!(fake.payloads(SHELL).len(), reads);
    }
    within("the news for others", changes.changed()).await;
    fake.push(SHELL, vec![updated(thread("a", "live"))]);
    shows(&client, &["live"]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_that_ends_while_the_shell_is_read_makes_the_next_read_fresh() {
    let version = Arc::new(AtomicU64::new(0));
    let read = version.clone();
    let fake = Fake::start(move |tag, _, id| match tag {
        SHELL => {
            let title = read.load(Ordering::SeqCst).to_string();
            vec![chunk(id, vec![snapshot(&[thread("a", &title)])])]
        }
        "threads.moveWorkspace" => {
            read.fetch_add(1, Ordering::SeqCst);
            vec![ok(id, json!({}))]
        }
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let client = fake.client().await;
    for round in 1..=20 {
        let write = client.call("threads.moveWorkspace", json!({}));
        let (written, _) = tokio::join!(write, shell_snapshot(&client));
        written.unwrap();
        assert_eq!(titles(&client).await, [round.to_string()]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn whether_a_thread_exists_is_asked_of_t3_even_while_a_shell_is_kept() {
    let (fake, there) = listing(vec![]).await;
    let client = fake.client().await;
    assert!(titles(&client).await.is_empty());
    let id = "thread-0123456789abcdef01234567";
    let mut arrived = thread(id, "moved here by another host");
    arrived["projectId"] = json!("p");
    *there.lock().unwrap() = vec![arrived];
    let taken = crate::host::pick_thread_id(&client, Some(id)).await;
    assert_eq!(taken.unwrap_err(), format!("Thread {id} already exists."));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_kept_shell_ends_with_its_connection() {
    let (fake, there) = listing(vec![thread("a", "before")]).await;
    let client = fake.client().await;
    let mut changes = thread_changes(&client).await.unwrap();
    assert_eq!(titles(&client).await, ["before"]);
    within("the first news", changes.changed()).await;
    *there.lock().unwrap() = vec![thread("a", "after")];
    fake.drop_connection();
    within("the news after the connection came back", async {
        while fake.payloads(SHELL).len() < 2 {
            changes.changed().await.unwrap();
        }
    })
    .await;
    until("the connection".to_owned(), || client.connected()).await;
    assert_eq!(titles(&client).await, ["after"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_watch_of_threads_ends_when_t3_is_gone_for_good() {
    let (fake, _) = listing(vec![thread("a", "a")]).await;
    let client = fake.client().await;
    let mut changes = thread_changes(&client).await.unwrap();
    within("the first news", changes.changed()).await;
    fake.close();
    within("the end", async {
        while changes.changed().await.is_some() {}
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn each_kind_of_news_changes_what_is_kept() {
    let (fake, _) = listing(vec![thread("a", "a"), thread("b", "b"), thread("c", "c")]).await;
    let client = fake.client().await;
    assert_eq!(titles(&client).await, ["a", "b", "c"]);
    fake.push(
        SHELL,
        vec![
            json!({"kind": "thread.removed", "location": "active", "threadId": "a"}),
            json!({"kind": "thread.removed", "location": "archive", "threadId": "b"}),
            json!({"kind": "thread.updated", "location": "archive", "thread": thread("c", "c")}),
            json!({"kind": "project.updated", "project": {"id": "q", "workspaceRoot": "/other"}}),
            json!({"kind": "snapshot", "resolvedRepositoryIdentityRoots": ["/repo"], "snapshot": {
                "projects": [{"id": "p", "workspaceRoot": "/repo", "repositoryIdentity": {}}],
                "threads": []}}),
            updated(thread("d", "d")),
        ],
    );
    shows(&client, &["b", "d"]).await;
    let shell = shell_snapshot(&client).await.unwrap();
    let projects = &shell["snapshot"]["projects"];
    assert_eq!(projects.as_array().map(Vec::len), Some(2));
    assert!(projects[0]["repositoryIdentity"].is_object());
    fake.push(
        SHELL,
        vec![
            json!({"kind": "project.removed", "projectId": "p"}),
            updated(thread("e", "e")),
        ],
    );
    shows(&client, &["b", "d", "e"]).await;
    let shell = shell_snapshot(&client).await.unwrap();
    assert_eq!(shell["snapshot"]["projects"][0]["id"], "q");
    fake.push(SHELL, vec![snapshot(&[thread("z", "z")])]);
    shows(&client, &["z"]).await;
    assert_eq!(fake.payloads(SHELL).len(), 1);
    fresh_shell(&client).await.unwrap();
    assert_eq!(fake.payloads(SHELL).len(), 2);
}
