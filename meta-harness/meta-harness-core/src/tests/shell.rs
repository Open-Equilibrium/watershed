use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, ok};
use super::{until, within};
use crate::host::{fresh_shell, shell_snapshot, thread_changes};
use crate::t3::{Client, RESOLVED, SHELL};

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

async fn titles_after(client: &Client, sequence: u64) -> Vec<String> {
    within("the sequence", async {
        while shell_snapshot(client).await.unwrap()["snapshot"]["snapshotSequence"] != sequence {
            tokio::task::yield_now().await;
        }
    })
    .await;
    write(client).await;
    titles(client).await
}

async fn write(client: &Client) {
    let command = json!({"type": "thread.metadata.update"});
    client.dispatch(command).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_after_an_own_write_asks_only_for_what_is_new_and_shows_the_write() {
    let threads = (0..300).map(|n| thread(&format!("t{n}"), "same")).collect();
    let (fake, there) = resuming(There {
        sequence: 7,
        threads,
        ..There::default()
    })
    .await;
    let client = fake.client().await;
    assert_eq!(titles(&client).await.len(), 300);
    for title in ["first", "second"] {
        there.lock().unwrap().put("t7", title);
        write(&client).await;
        for _ in 0..3 {
            let shown = titles(&client).await;
            assert_eq!(shown.len(), 300);
            assert_eq!(shown[7], title);
        }
    }
    assert_eq!(fake.payloads(SHELL), [json!({}), after(7), after(8)]);
    fake.push(
        SHELL,
        vec![json!({"kind": "thread.removed", "location": "active", "threadId": "t7", "sequence": 40})],
    );
    within("the removal", async {
        while titles(&client).await.len() == 300 {
            tokio::task::yield_now().await;
        }
    })
    .await;
    let everybody = fresh_shell(&client).await.unwrap();
    assert_eq!(
        everybody["snapshot"]["threads"].as_array().unwrap().len(),
        299
    );
    assert_eq!(fake.payloads(SHELL)[3..], [after(40)]);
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
async fn a_follower_reads_nothing_again_for_an_own_write() {
    let (fake, there) = resuming(There::default()).await;
    let client = fake.client().await;
    let mut changes = thread_changes(&client).await.unwrap();
    within("the first news", changes.changed()).await.unwrap();
    for n in 0..5 {
        write(&client).await;
        let title = format!("live {n}");
        there.lock().unwrap().put("a", &title);
        let news = there.lock().unwrap().told.last().unwrap().clone();
        fake.push(SHELL, vec![news]);
        within("the news", changes.changed()).await.unwrap();
    }
    assert_eq!(fake.payloads(SHELL), [json!({})]);
    assert_eq!(titles(&client).await, ["live 4"]);
    assert_eq!(fake.payloads(SHELL).len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_in_a_terminal_reads_no_threads_again() {
    let (fake, _) = resuming(There::default()).await;
    let client = fake.client().await;
    titles(&client).await;
    for call in ["terminal.write", "terminal.resize"] {
        client.call(call, json!({})).await.unwrap();
        titles(&client).await;
    }
    assert_eq!(fake.payloads(SHELL).len(), 1);
    client.call("terminal.open", json!({})).await.unwrap();
    titles(&client).await;
    assert_eq!(fake.payloads(SHELL).len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_removed_meanwhile_is_gone_after_a_write() {
    let (fake, there) = resuming(There::default()).await;
    let client = fake.client().await;
    titles(&client).await;
    write(&client).await;
    let shell = shell_snapshot(&client).await.unwrap();
    assert_eq!(shell["snapshot"][RESOLVED], json!(["/repo"]));
    let removed = json!({"kind": "project.removed", "projectId": "p"});
    there.lock().unwrap().tell(removed);
    write(&client).await;
    let shell = shell_snapshot(&client).await.unwrap();
    assert_eq!(shell["snapshot"]["projects"], json!([]));
    assert_eq!(shell["snapshot"][RESOLVED], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_whole_list_is_read_when_t3_cannot_tell_what_is_new() {
    let whole = |title: &str, sequence: u64| {
        let mut whole = snapshot(&[thread("a", title)]);
        whole["snapshot"]["snapshotSequence"] = sequence.into();
        whole
    };
    let fake = Fake::start(
        move |tag, payload, id| match (tag, &payload["afterSequence"]) {
            (SHELL, Value::Null) => vec![chunk(id, vec![whole("asked for again", 5)])],
            (SHELL, after) if after == 5 => {
                vec![chunk(id, vec![json!({"kind": "snapshot-required"})])]
            }
            (SHELL, _) => vec![],
            _ => vec![ok(id, json!({}))],
        },
    )
    .await;
    let client = fake.client().await;
    titles(&client).await;
    write(&client).await;
    assert_eq!(titles(&client).await, ["asked for again"]);
    assert_eq!(fake.payloads(SHELL), [json!({}), after(5), json!({})]);
    fake.push(SHELL, vec![json!({"kind": "cursor", "sequence": 6})]);
    let instead = async {
        fake.received(SHELL, 4).await;
        fake.push(SHELL, vec![whole("sent instead of the news", 9)]);
    };
    let (shown, ()) = tokio::join!(titles_after(&client, 6), instead);
    assert_eq!(shown, ["sent instead of the news"]);
    assert_eq!(fake.payloads(SHELL)[3], after(6));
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
