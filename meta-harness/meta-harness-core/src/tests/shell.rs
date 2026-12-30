use std::sync::atomic::{AtomicBool, Ordering};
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
    for call in ["terminal.write", "terminal.resize"] {
        client.call(call, json!({})).await.unwrap();
        titles(&client).await;
    }
    assert_eq!(fake.payloads(SHELL).len(), 1);
    fake.close();
    within("the end of the watch", async {
        while changes.changed().await.is_some() {}
    })
    .await;
    assert!(thread_changes(&client).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_that_ends_while_the_shell_is_read_makes_the_next_read_fresh() {
    let unanswered = AtomicBool::new(true);
    let fake = Fake::start(move |tag, _, id| match tag {
        SHELL if unanswered.swap(false, Ordering::SeqCst) => vec![],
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
async fn a_shell_that_ends_after_each_snapshot_is_asked_for_again_ever_more_slowly() {
    let fake = Fake::start(|tag, _, id| match tag {
        SHELL => vec![chunk(id, vec![snapshot(&[])]), ok(id, json!({}))],
        _ => vec![],
    })
    .await;
    let client = fake.client().await;
    let since = Instant::now();
    let _changes = thread_changes(&client).await.unwrap();
    fake.received(SHELL, 3).await;
    assert!(since.elapsed() >= Duration::from_secs(3));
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
    let archived = json!({"kind": "thread.updated", "location": "archive",
        "thread": thread("b", "b")});
    fake.push(SHELL, vec![archived]);
    shows(&client, &["a"]).await;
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
    let reads = fake.payloads(SHELL).len();
    let free = "thread-89abcdef0123456789abcdef";
    let taken = crate::host::pick_thread_id(&client, Some(free)).await;
    assert_eq!(taken.unwrap(), free);
    assert_eq!(fake.payloads(SHELL).len(), reads);
}

#[derive(Default)]
struct There {
    sequence: u64,
    threads: Vec<Value>,
    told: Vec<Value>,
}

impl There {
    fn put(&mut self, id: &str, title: &str) {
        self.threads.retain(|known| known["id"] != id);
        self.threads.push(thread(id, title));
        self.tell(updated(thread(id, title)));
    }

    fn tell(&mut self, mut news: Value) {
        self.sequence += 1;
        news["sequence"] = self.sequence.into();
        self.told.push(news);
    }

    fn answer(&self, payload: &Value) -> Vec<Value> {
        let Some(after) = payload["afterSequence"].as_u64() else {
            let mut whole = snapshot(&self.threads);
            whole["snapshot"]["snapshotSequence"] = self.sequence.into();
            return vec![whole];
        };
        let mut news = vec![
            json!({"kind": "snapshot", "resolvedRepositoryIdentityRoots": ["/repo"],
            "snapshot": {"projects": [{"id": "p", "workspaceRoot": "/repo"}], "threads": [],
                "snapshotSequence": self.sequence + 1000}}),
        ];
        let since = |item: &&Value| item["sequence"].as_u64() > Some(after);
        news.extend(self.told.iter().filter(since).cloned());
        news.push(json!({"kind": "synchronized", "throughSequence": self.sequence}));
        news
    }
}

async fn resuming(there: There) -> (Fake, Arc<Mutex<There>>) {
    let there = Arc::new(Mutex::new(there));
    let read = there.clone();
    let fake = Fake::start(move |tag, payload, id| match tag {
        SHELL => {
            let news = read.lock().unwrap().answer(payload);
            news.into_iter().map(|item| chunk(id, vec![item])).collect()
        }
        _ => vec![ok(id, json!({}))],
    })
    .await;
    (fake, there)
}

fn after(sequence: u64) -> Value {
    json!({"afterSequence": sequence, "requestCompletionMarker": true})
}

async fn write(client: &Client) {
    let command = json!({"type": "thread.metadata.update"});
    client.dispatch(command).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fresh_read_shows_what_others_changed_and_asks_only_for_what_is_new() {
    let (fake, there) = resuming(There::default()).await;
    let client = fake.client().await;
    assert!(titles(&client).await.is_empty());
    there.lock().unwrap().put("a", "moved here by another host");
    assert!(titles(&client).await.is_empty());
    let shell = fresh_shell(&client).await.unwrap();
    assert_eq!(shell["snapshot"]["threads"][0]["id"], "a");
    assert_eq!(fake.payloads(SHELL), [json!({}), after(0)]);
    let removed = json!({"kind": "project.removed", "projectId": "p"});
    there.lock().unwrap().tell(removed);
    let shell = fresh_shell(&client).await.unwrap();
    assert_eq!(
        shell["snapshot"]["resolvedRepositoryIdentityRoots"],
        json!([])
    );
    let gone =
        json!({"kind": "thread.removed", "location": "active", "threadId": "a", "sequence": 40});
    fake.push(SHELL, vec![gone]);
    shows(&client, &[]).await;
    fresh_shell(&client).await.unwrap();
    assert_eq!(fake.payloads(SHELL).last(), Some(&after(40)));

    let mut changes = thread_changes(&client).await.unwrap();
    within("the first news", changes.changed()).await.unwrap();
    write(&client).await;
    let reads = fake.payloads(SHELL).len();
    fake.push(SHELL, vec![updated(thread("c", "c"))]);
    within("the news", changes.changed()).await.unwrap();
    assert_eq!(fake.payloads(SHELL).len(), reads);
}

#[tokio::test(flavor = "multi_thread")]
async fn each_of_two_clients_that_write_at_once_sees_its_own_write() {
    let (fake, there) = resuming(There::default()).await;
    let client = fake.client().await;
    assert!(titles(&client).await.is_empty());
    let each = (0..8).map(|n| {
        let (client, there) = (client.clone(), there.clone());
        tokio::spawn(async move {
            for round in 0..20 {
                let title = format!("{n} {round}");
                there.lock().unwrap().put(&format!("t{n}"), &title);
                write(&client).await;
                assert!(titles(&client).await.contains(&title), "{title}");
            }
        })
    });
    for writer in each.collect::<Vec<_>>() {
        within("a writer", writer).await.unwrap();
    }
    let asked = fake.payloads(SHELL);
    assert!(asked[1..].iter().all(|ask| ask["afterSequence"].is_u64()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_from_before_a_restart_of_t3_is_never_continued() {
    let (fake, there) = resuming(There {
        sequence: 90,
        threads: vec![thread("a", "before")],
        ..There::default()
    })
    .await;
    let client = fake.client().await;
    assert_eq!(titles(&client).await, ["before"]);
    *there.lock().unwrap() = There {
        sequence: 95,
        threads: vec![thread("b", "after")],
        ..There::default()
    };
    fake.drop_connection();
    fake.accepted(2).await;
    until("the connection".to_owned(), || client.connected()).await;
    write(&client).await;
    assert_eq!(titles(&client).await, ["after"]);
    assert_eq!(fake.payloads(SHELL), [json!({}), json!({})]);
}
