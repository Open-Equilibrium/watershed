use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, ok};
use super::{until, within};
use crate::host::{fresh_shell, shell_snapshot, thread_changes};
use crate::t3::{Client, SHELL};

const KNOWN: &str = "orchestration.getThreadLinkMetadata";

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
        KNOWN => {
            let there = read.lock().unwrap();
            let known = there
                .iter()
                .map(|t| (t["id"].as_str().unwrap().to_owned(), t.clone()));
            vec![ok(id, Value::Object(known.collect()))]
        }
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
    within("the first news", changes.changed()).await.unwrap();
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
        within("the news for others", changes.changed())
            .await
            .unwrap();
    }
    fake.push(SHELL, vec![updated(thread("a", "live"))]);
    shows(&client, &["live"]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_that_ends_while_the_shell_is_read_makes_the_next_read_fresh() {
    let asked = AtomicU64::new(0);
    let fake = Fake::start(move |tag, _, id| match tag {
        SHELL if asked.fetch_add(1, Ordering::SeqCst) == 0 => vec![],
        SHELL => vec![chunk(id, vec![snapshot(&[thread("a", "new")])])],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let client = fake.client().await;
    let write = async {
        fake.received(SHELL, 1).await;
        let moved = client.call("threads.moveWorkspace", json!({})).await;
        moved.unwrap();
        fake.push(SHELL, vec![snapshot(&[thread("a", "old")])]);
    };
    let (_, seen) = tokio::join!(write, titles(&client));
    assert_eq!(seen, ["old"]);
    assert_eq!(titles(&client).await, ["new"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn news_that_make_no_sense_change_nothing_and_later_ones_still_arrive() {
    let (fake, _) = listing(vec![thread("a", "a")]).await;
    let client = fake.client().await;
    assert_eq!(titles(&client).await, ["a"]);
    let before = shell_snapshot(&client).await.unwrap()["snapshot"].clone();
    let valid = [
        json!({"kind": "snapshot", "snapshot": {"threads": []}}),
        json!({"kind": "snapshot", "resolvedRepositoryIdentityRoots": [],
            "snapshot": {"projects": []}}),
        json!({"kind": "project.updated", "project": {"id": "p"}}),
        json!({"kind": "project.removed", "projectId": "p"}),
        json!({"kind": "thread.updated", "location": "active", "thread": {"id": "a"}}),
        json!({"kind": "thread.updated", "location": "archive", "thread": {"id": "a"}}),
        json!({"kind": "thread.removed", "location": "active", "threadId": "a"}),
    ];
    let odd = [json!(5), json!("odd"), json!(null), json!([1]), json!({})];
    let fields = [
        "/snapshot",
        "/snapshot/threads",
        "/snapshot/projects",
        "/project",
        "/project/id",
        "/projectId",
        "/thread",
        "/thread/id",
        "/threadId",
    ];
    let mut news: Vec<Value> = odd.to_vec();
    for (event, field) in valid
        .iter()
        .flat_map(|event| fields.map(|field| (event, field)))
    {
        for odd in &odd {
            let mut event = event.clone();
            let names_another =
                (field.ends_with("Id") || field.ends_with("/id")) && odd.is_string();
            if let Some(value) = event.pointer_mut(field)
                && !names_another
            {
                *value = odd.clone();
                news.push(event);
            }
        }
    }
    news.push(updated(thread("b", "b")));
    fake.push(SHELL, news);
    shows(&client, &["a", "b"]).await;
    let mut after = shell_snapshot(&client).await.unwrap()["snapshot"].clone();
    after["threads"].as_array_mut().unwrap().pop();
    assert_eq!(after, before);
    assert_eq!(fake.payloads(SHELL).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_whole_snapshot_becomes_the_first_one() {
    let odd = json!({"title": "without an id"});
    let known = json!({"id": "p", "workspaceRoot": "/repo"});
    let fake = Fake::start(move |_, _, id| {
        let identity = json!({"kind": "snapshot", "resolvedRepositoryIdentityRoots": ["/repo"],
            "snapshot": {"projects": [known]}});
        let projects = json!({"kind": "snapshot", "snapshot": {"projects": [known]}});
        let news = vec![snapshot(std::slice::from_ref(&odd)), identity, projects];
        let whole = vec![snapshot(&[thread("a", "a")])];
        vec![chunk(id, news), chunk(id, whole)]
    })
    .await;
    assert_eq!(titles(&fake.client().await).await, ["a"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_that_ends_after_each_snapshot_is_asked_for_again_slowly_and_told_once() {
    let asks: Arc<Mutex<Vec<Instant>>> = Arc::default();
    let log = asks.clone();
    let fake = Fake::start(move |tag, _, id| match tag {
        SHELL => {
            log.lock().unwrap().push(Instant::now());
            vec![
                chunk(id, vec![snapshot(&[thread("a", "a")])]),
                ok(id, json!({})),
            ]
        }
        _ => vec![],
    })
    .await;
    let client = fake.client().await;
    let told = Arc::new(AtomicU64::new(0));
    let (follower, count) = (client.clone(), told.clone());
    let following = tokio::spawn(async move {
        let count = |_: &Value| {
            count.fetch_add(1, Ordering::SeqCst);
        };
        follower.follow_shell(count).await;
    });
    fake.received(SHELL, 3).await;
    client.close();
    within("the end of the follower", following).await.unwrap();
    let asks = asks.lock().unwrap();
    let pauses = [asks[1] - asks[0], asks[2] - asks[1]];
    assert!(
        pauses[0] >= Duration::from_secs(1) && pauses[1] >= Duration::from_secs(2),
        "{pauses:?}"
    );
    assert_eq!(told.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_is_closed_follows_no_threads() {
    let (fake, _) = listing(vec![]).await;
    let client = fake.client().await;
    client.close();
    let refused = thread_changes(&client).await.err();
    assert_eq!(refused.as_deref(), Some("T3 closed the connection"));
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
async fn a_free_thread_id_is_taken_without_reading_the_whole_list() {
    let (fake, _) = listing(vec![thread("a", "another")]).await;
    let client = fake.client().await;
    let id = "thread-0123456789abcdef01234567";
    let taken = crate::host::pick_thread_id(&client, Some(id)).await;
    assert_eq!(taken.unwrap(), id);
    assert_eq!(fake.payloads(KNOWN), [json!({"threadIds": [id]})]);
    assert!(fake.payloads(SHELL).is_empty());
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
    let ended = async { while changes.changed().await.is_some() {} };
    within("the end of the watch", ended).await;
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
