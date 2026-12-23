use super::*;
use meta_harness_core::AgentEvent;
use serde_json::Value;
use std::collections::BTreeSet;

const RECORDS: [&str; 13] = [
    "attempts",
    "checkpointScopes",
    "checkpoints",
    "contextHandoffs",
    "contextTransfers",
    "nodes",
    "plans",
    "providerSessions",
    "providerThreads",
    "providerTurns",
    "runs",
    "runtimeRequests",
    "subagents",
];

struct Read {
    whole: Value,
    window: Value,
    pages: Vec<Vec<Value>>,
}

fn rows(projection: &Value) -> Vec<Value> {
    items(&projection["visibleTurnItems"])
}

fn items(rows: &Value) -> Vec<Value> {
    let rows = rows.as_array().unwrap().iter();
    rows.map(|row| row["item"].clone()).collect()
}

fn list<'a>(read: &'a Value, name: &str) -> &'a Vec<Value> {
    read["projection"][name].as_array().unwrap()
}

async fn page(home: &Path, thread: &str, cursor: &Value, more: &str) -> Value {
    let cursor = cursor.as_str().unwrap();
    let path = format!("/api/orchestration/threads/{thread}/history?cursor={cursor}{more}");
    t3_get(home, &path).await
}

async fn read(home: &Path, thread: &str) -> Read {
    let whole = json!({"threadId": thread});
    let whole = t3_call(home, "orchestration.subscribeThread", whole).await;
    let window = json!({"threadId": thread, "acceptBoundedSnapshot": true,
        "acceptPrunedOffWindowMessages": true});
    let window = t3_call(home, "orchestration.subscribeThread", window).await;
    let mut pages = Vec::new();
    let mut cursor = window["historyCursor"].clone();
    while cursor.is_string() {
        let older = page(home, thread, &cursor, "").await;
        pages.insert(0, items(&older["items"]));
        assert_eq!(
            older["nextCursor"].is_string(),
            older["hasMoreHistory"] == true
        );
        cursor = older["nextCursor"].clone();
    }
    Read {
        whole,
        window,
        pages,
    }
}

fn joined(read: &Read) -> Vec<Value> {
    let mut joined = read.pages.concat();
    joined.extend(rows(&read.window["projection"]));
    joined
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_thread_opens_as_a_window_and_its_pages_hold_the_rest() {
    let dir = tempdir::Dir::new();
    let home = dir.path().join("home");
    let (service, host) = start_service(&home).await;
    let repo = dir.path().join("repo");
    seed_repo(&repo);
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start("append one", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    tell(&thread, "append gone").await;
    wait(&thread, completed(2)).await;
    thread.revert(2, true).await.unwrap();
    wait(&thread, |s| s.turns.len() == 1).await;
    for turn in 2..=14 {
        tell(&thread, "steps 5").await;
        wait(&thread, completed(turn)).await;
    }

    let turns = read(&home, thread.id()).await;
    assert_eq!(turns.window["hasMoreHistory"], true);
    assert!(list(&turns.window, "runs").len() < list(&turns.whole, "runs").len());
    assert_eq!(joined(&turns), rows(&turns.whole["projection"]));
    assert!(
        turns
            .pages
            .concat()
            .iter()
            .all(|item| item["text"] != "append gone")
    );

    let asked = json!({"threadId": thread.id(), "fields": RECORDS});
    let records = t3_call(&home, "orchestration.getThreadProjection", asked).await;
    for name in RECORDS {
        assert_eq!(records[name], turns.whole["projection"][name], "{name}");
    }
    assert_eq!(records["turnItems"], json!([]));

    let prompts = |items: &[Value]| {
        let prompts = items.iter().filter(|item| item["type"] == "user_message");
        prompts
            .map(|item| item["messageId"].clone())
            .collect::<Vec<_>>()
    };
    let window = &turns.window["historyCursor"];
    let said = page(&home, thread.id(), window, "&view=conversation").await;
    let said = items(&said["items"]);
    assert_eq!(prompts(&said), prompts(&turns.pages.concat()));
    assert!(said.iter().all(|item| item["type"] != "command_execution"));

    tell(&thread, "steps 700").await;
    wait(&thread, completed(15)).await;
    let long = read(&home, thread.id()).await;
    assert_eq!(joined(&long), rows(&long.whole["projection"]));
    let held = rows(&long.window["projection"]);
    assert_eq!(prompts(&held), Vec::<Value>::new());
    let newest = list(&long.window, "runs").last().unwrap();
    let mut messages = list(&long.window, "messages").iter();
    assert!(
        messages.any(|told| told["id"] == newest["userMessageId"] && told["text"] == "steps 700")
    );

    tell(&thread, "print 3").await;
    wait(&thread, |s| {
        s.transcript
            .last()
            .is_some_and(|i| i.kind == meta_harness_core::ItemKind::CommandExecution)
    })
    .await;
    let running = read(&home, thread.id()).await;
    let command = rows(&running.window["projection"]).pop().unwrap();
    let held = command["id"].as_str().unwrap();
    let node = held.replacen("turn-item:", "node:", 1);
    let mut nodes = list(&running.window, "nodes").iter();
    assert!(nodes.any(|known| known["id"] == node && known["status"] == "running"));
    let asked = json!({"threadId": thread.id(), "itemId": held});
    let item = &t3_call(&home, "orchestration.getTurnItem", asked).await["item"];
    assert_eq!(
        (&item["id"], &item["status"]),
        (&command["id"], &command["status"])
    );
    thread.stop().await.unwrap();

    let fork = project
        .open(&thread.fork(14, None).await.unwrap())
        .await
        .unwrap();
    tell(&fork, "append fork").await;
    wait(&fork, completed(1)).await;
    let forked = read(&home, fork.id()).await;
    assert_eq!(joined(&forked), rows(&forked.whole["projection"]));

    wait(&thread, |s| {
        s.turns.last().is_some_and(|turn| turn.ended_ms.is_some())
    })
    .await;
    let known = [shown(&thread).await, shown(&fork).await];
    service.stop().await;
    let (_service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let fork = project.open(fork.id()).await.unwrap();
    let thread = project.open(thread.id()).await.unwrap();
    let now = [shown(&thread).await, shown(&fork).await];
    for (now, known) in now.iter().zip(&known) {
        assert_eq!(now["turns"], known["turns"]);
        assert_eq!(now["statistics"], known["statistics"]);
        let items = |shown: &Value| shown["items"].as_array().unwrap().clone();
        let gone = items(known)
            .into_iter()
            .filter(|item| !items(now).contains(item));
        assert_eq!(gone.collect::<Vec<_>>(), Vec::<Value>::new());
        assert_eq!(items(now).len(), items(known).len());
    }
    assert_pages_are_the_thread(&thread).await;
    assert_eq!(thread.revert(3, false).await.unwrap(), "steps 5");
    wait(&thread, |s| s.turns.len() == 1).await;
}

async fn assert_pages_are_the_thread(thread: &remote::Thread) {
    let whole = thread.snapshot().await.unwrap();
    let (window, _events) = thread.subscribe_through(&Reach::Window).await.unwrap();
    let mut pages = vec![window.transcript.clone()];
    let mut cursor = window.earlier.clone();
    let mut from_first = None;
    while let Some(from) = cursor {
        let page = thread.earlier(&from).await.unwrap();
        assert!(page.sequence >= window.sequence);
        from_first = from_first.or(page.from);
        pages.push(page.items);
        cursor = page.cursor;
    }
    assert!(pages.len() > 1);
    let joined = pages.iter().rev().flatten();
    assert_eq!(
        joined.collect::<Vec<_>>(),
        whole.transcript.iter().collect::<Vec<_>>()
    );
    assert_eq!(window.turns, whole.turns);

    let reach = Reach::Item(from_first.unwrap());
    let again = thread.snapshot_through(&reach).await.unwrap();
    assert!(whole.transcript.ends_with(&again.transcript));
    let read = pages[0].len() + pages[1].len();
    assert_eq!(again.transcript.len(), read);
}

async fn shown(thread: &remote::Thread) -> Value {
    let snapshot = thread.snapshot().await.unwrap();
    let items = snapshot.transcript.iter().map(|item| {
        let mut item = json!(item);
        item["id"].take();
        item.to_string()
    });
    let items: BTreeSet<_> = items.collect();
    json!({"items": items, "turns": snapshot.turns, "statistics": thread.statistics().await.unwrap()})
}

#[tokio::test(flavor = "multi_thread")]
async fn what_waits_for_a_person_above_the_window_is_asked_when_it_opens() {
    let dir = tempdir::Dir::new();
    let home = dir.path().join("home");
    let (_service, host) = start_service(&home).await;
    let repo = dir.path().join("repo");
    seed_repo(&repo);
    let project = host.project(&repo).await.unwrap();
    let mut asked = Vec::new();
    for (script, permissions) in [
        ("beside ask", Permissions::Supervised),
        ("beside secret", Permissions::FullAccess),
    ] {
        let thread = project
            .start(start("steps 5", worktree(), permissions))
            .await
            .unwrap();
        wait(&thread, completed(1)).await;
        let (_, mut events) = thread.subscribe_through(&Reach::Window).await.unwrap();
        tell(&thread, script).await;
        let mut requests = Vec::new();
        let mut steps = 0;
        while steps < 700 || requests.is_empty() {
            match events.recv().await.unwrap().unwrap().event {
                AgentEvent::RequestOpened { request } => requests.push(request),
                AgentEvent::ItemCompleted { .. } => steps += 1,
                _ => {}
            }
        }
        let read = read(&home, thread.id()).await;
        let waiting = |item: &&Value| item["status"] == "waiting";
        let shown = rows(&read.window["projection"]);
        assert_eq!(shown.iter().find(waiting), None);
        asked.push((thread.id().to_owned(), requests));
    }
    drop((project, host));

    let host = remote::Host::connect(&home, "again").await.unwrap();
    let project = host.project(&repo).await.unwrap();
    for (thread, requests) in asked {
        let thread = project.open(&thread).await.unwrap();
        let (snapshot, mut events) = thread.subscribe_through(&Reach::Window).await.unwrap();
        let mut known = snapshot.requests;
        while known.is_empty() {
            let wait = std::time::Duration::from_secs(20);
            let told = tokio::time::timeout(wait, events.recv()).await.unwrap();
            let told = told.unwrap().unwrap();
            if let AgentEvent::RequestOpened { request } = told.event
                && told.sequence > snapshot.sequence
            {
                known.push(request);
            }
        }
        assert_eq!(known, requests);
        thread.stop().await.unwrap();
    }
}
