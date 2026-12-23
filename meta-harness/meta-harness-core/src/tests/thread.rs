use std::sync::Arc;

use crate::api::ThreadCall;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::fake_t3::{Fake, chunk, fail, ok};
use super::within;
use crate::backlog::Receiver;
use crate::event::{AgentEvent, ItemDetail, ItemKind, ItemStatus, RequestId};
use crate::thread::{Leaving, Resumed, StreamPoint, Thread, ThreadEvent};
use crate::{ModelChoice, Permissions};

pub(super) const SUBSCRIBE: &str = "orchestration.subscribeThread";
pub(super) const RECORDS: &str = "orchestration.getThreadProjection";
pub(super) const COMMAND: &str = "orchestration.dispatchCommand";

pub(super) fn projection(records: Value) -> Value {
    let mut projection = json!({
        "thread": {
            "id": "thread-1",
            "title": "Build it",
            "branch": "main",
            "worktreePath": null,
            "runtimeMode": "full-access",
            "modelSelection": {"instanceId": "scripted", "model": "scripted", "options": []},
        },
        "runs": [], "attempts": [], "providerThreads": [], "providerTurns": [],
        "runtimeRequests": [], "messages": [], "turnItems": [], "checkpoints": [],
    });
    for (key, value) in records.as_object().into_iter().flatten() {
        projection[key] = value.clone();
    }
    projection
}

pub(super) fn run(id: &str, ordinal: u64, status: &str, message: &str) -> Value {
    json!({
        "id": id, "ordinal": ordinal, "status": status, "userMessageId": message,
        "startedAt": "2026-11-15T10:00:00.000Z", "completedAt": null,
    })
}

pub(super) async fn attach(fake: &Fake) -> Thread {
    let client = fake.client().await;
    Thread::follow(client, "thread-1".to_owned(), "/repo".to_owned())
        .await
        .unwrap()
}

pub(super) async fn follow(projection: Value, sequence: u64) -> (Fake, Thread) {
    follow_answering(projection, sequence, |_, _, id| vec![ok(id, json!({}))]).await
}

pub(super) async fn follow_answering(
    projection: Value,
    sequence: u64,
    answer: impl Fn(&str, &Value, &str) -> Vec<Message> + Send + 'static,
) -> (Fake, Thread) {
    let snapshot =
        json!({"kind": "snapshot", "snapshotSequence": sequence, "projection": projection});
    let fake = Fake::start(move |tag, payload, id| match tag {
        SUBSCRIBE => vec![chunk(id, vec![snapshot.clone()])],
        RECORDS => vec![ok(id, json!({}))],
        _ => answer(tag, payload, id),
    })
    .await;
    let thread = attach(&fake).await;
    (fake, thread)
}

pub(super) fn event(sequence: u64, kind: &str, payload: Value) -> Value {
    json!({"kind": "event", "sequence": sequence, "event": {"type": kind, "payload": payload}})
}

pub(super) async fn until_sequence(
    fake: &Fake,
    events: &mut Receiver<ThreadEvent>,
    sequence: u64,
) -> Vec<AgentEvent> {
    fake.push(
        SUBSCRIBE,
        vec![event(
            sequence,
            "checkpoint.captured",
            json!({"id": "sentinel"}),
        )],
    );
    let mut seen = Vec::new();
    loop {
        let next = within("the event", events.recv())
            .await
            .expect("the thread still follows");
        if next.sequence == sequence {
            return seen;
        }
        seen.push(next.event);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_that_does_not_read_is_cut_off_and_starts_again_from_the_current_state() {
    let item = |text: &str| {
        json!({"id": "a", "runId": "r", "type": "assistant_message",
        "status": "running", "ordinal": 1, "text": text})
    };
    let (fake, thread) = follow(projection(json!({"turnItems": [item("")]})), 1).await;
    let (_, mut slow) = thread.subscribe();
    let (_, mut quick) = thread.subscribe();
    let mut text = String::new();
    for at in 1..=4 {
        text += &"x".repeat(3 * 1024 * 1024);
        fake.push(
            SUBSCRIBE,
            vec![event(2 * at, "turn-item.updated", item(&text))],
        );
        until_sequence(&fake, &mut quick, 2 * at + 1).await;
    }
    assert!(slow.recv().await.is_none(), "what waited is dropped");
    let (now, _) = thread.subscribe();
    assert_eq!(now.transcript[0].text.len(), text.len());
}

pub(super) fn command(fake: &Fake) -> Value {
    let mut command = fake.payloads(COMMAND).pop().expect("a command was sent");
    for id in ["commandId", "messageId"] {
        command.as_object_mut().unwrap().remove(id);
    }
    command
}

fn missed(resumed: Resumed) -> (Vec<ThreadEvent>, StreamPoint) {
    match resumed {
        Resumed::Missed { events, point } => (events, point),
        Resumed::Snapshot(snapshot) => panic!("{snapshot:?} instead of the missed events"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_comes_back_gets_what_it_missed_and_nothing_else() {
    let written: Vec<_> = (0..200)
        .map(|n| {
            let mut item = written(&format!("old-{n}"), "assistant_message", &"x".repeat(1_000));
            item["status"] = json!("completed");
            item
        })
        .collect();
    let runs = json!([run("r", 1, "running", "m")]);
    let (fake, thread) = follow(projection(json!({"runs": runs, "turnItems": written})), 0).await;
    let _watching = thread.watch(Leaving::default(), Arc::default());
    let (snapshot, mut events) = thread.subscribe();
    let mut point = snapshot.point.clone().expect("a stream has a point");
    let reply = |sequence, text: &str| {
        event(
            sequence,
            "turn-item.updated",
            self::written("new", "assistant_message", text),
        )
    };
    fake.push(SUBSCRIBE, vec![reply(1, "One")]);
    let first = until_sequence(&fake, &mut events, 2).await;
    point.count += first.len() as u64 + 1;
    drop(events);
    let left = point.count;
    let (_, mut other) = thread.subscribe();
    let captured = event(5, "checkpoint.captured", json!({"id": "captured"}));
    fake.push(
        SUBSCRIBE,
        vec![reply(3, "One two"), reply(4, "One two three"), captured],
    );
    let mut heard = Vec::new();
    while heard
        .last()
        .is_none_or(|told: &ThreadEvent| told.sequence < 5)
    {
        heard.push(within("the event", other.recv()).await.unwrap());
    }

    let (resumed, mut events) = thread.resume(&point);
    let sent = json!(resumed).to_string().len();
    let whole = json!(snapshot).to_string().len();
    assert!(sent < 1_000 && whole > 200_000, "{sent} of {whole} bytes");
    let (told, point) = missed(resumed);
    assert_eq!(told, heard);
    let texts: Vec<_> = told
        .iter()
        .filter_map(|told| match &told.event {
            AgentEvent::ContentDelta { delta, .. } => Some((told.sequence, delta.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(texts, [(3, " two"), (4, " three")]);
    assert_eq!(told.last().map(|told| told.sequence), Some(5));
    assert_eq!(point.count, left + told.len() as u64);
    let (told, _) = missed(thread.resume(&point).0);
    assert_eq!(told, []);

    fake.push(SUBSCRIBE, vec![reply(6, "One two three four")]);
    let live = until_sequence(&fake, &mut events, 7).await;
    assert!(
        matches!(&live[..], [AgentEvent::ContentDelta { delta, .. }] if delta == " four"),
        "{live:?}"
    );
    let unknown = StreamPoint {
        stream: "another".to_owned(),
        ..point.clone()
    };
    let ahead = StreamPoint {
        count: point.count + 1_000,
        ..point.clone()
    };
    for _ in 0..3 {
        drop(thread.resume(&point));
    }
    assert_eq!(thread.listeners(), 3, "two listen and one just left");
    for since in [unknown, ahead] {
        let Resumed::Snapshot(now) = thread.resume(&since).0 else {
            panic!("{since:?} names nothing the host told")
        };
        assert_eq!(now.transcript.last().unwrap().text, "One two three four");
    }
}

#[tokio::test]
async fn a_thread_nobody_listens_to_records_nothing_not_even_its_text() {
    let runs = json!([run("r", 1, "running", "m")]);
    let items = json!([written("t", "reasoning", "Hm")]);
    let (fake, thread) = follow(projection(json!({"runs": runs, "turnItems": items})), 0).await;
    drop(thread.subscribe());
    assert!(thread.recorded().is_some());
    fake.push(SUBSCRIBE, vec![delta(1, "turn-item", "t", 2, ", so")]);
    super::until("the text".to_owned(), || thread.snapshot().sequence == 1).await;
    assert_eq!(thread.recorded(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_away_for_too_long_a_text_gets_the_thread_as_it_is() {
    let runs = json!([run("r", 1, "running", "m")]);
    let (fake, thread) = follow(projection(json!({"runs": runs})), 0).await;
    let _watching = thread.watch(Leaving::default(), Arc::default());
    let (snapshot, events) = thread.subscribe();
    let point = snapshot.point.expect("a stream has a point");
    drop(events);
    let (_, mut other) = thread.subscribe();
    let mut text = String::new();
    let mut updates = Vec::new();
    for sequence in 1..=2_000 {
        text.push_str("ab ");
        updates.push(event(
            sequence,
            "turn-item.updated",
            written("new", "assistant_message", &text),
        ));
    }
    fake.push(SUBSCRIBE, updates);
    until_sequence(&fake, &mut other, 2_001).await;
    let Resumed::Snapshot(now) = thread.resume(&point).0 else {
        panic!("2,000 events cost more than the thread itself")
    };
    assert_eq!(now.transcript.last().unwrap().text, text);
}

#[tokio::test(flavor = "multi_thread")]
async fn live_changes_become_the_agent_events_liquid_shows() {
    let (fake, thread) = follow(
        projection(json!({
            "runs": [run("r1", 1, "running", "m1")],
            "messages": [{"id": "m1", "text": "go"}],
            "attempts": [{"id": "a1", "runId": "r1"}, {"id": "a2", "runId": "r2"}],
        })),
        5,
    )
    .await;
    let (_, mut events) = thread.subscribe();
    fake.push(
        SUBSCRIBE,
        vec![
            event(3, "run.updated", json!({"id": "r1", "ordinal": 1, "status": "failed"})),
            event(5, "run.updated", json!({"id": "r1", "ordinal": 1, "status": "failed"})),
            event(6, "run.created", json!({"id": "r2", "ordinal": 2, "status": "queued", "userMessageId": "m2"})),
            event(7, "run.updated", json!({"id": "r1", "ordinal": 1, "status": "completed",
                "completedAt": "2026-11-15T10:01:00.000Z"})),
            event(8, "run.updated", json!({"id": "r2", "ordinal": 2, "status": "starting"})),
            event(9, "run.updated", json!({"id": "r2", "ordinal": 2, "status": "running"})),
            event(10, "turn-item.updated", json!({"id": "c1", "runId": "r2", "type": "command_execution",
                "status": "running", "input": "npm test\n--watch", "startedAt": "2026-11-15T10:02:00.000Z"})),
            event(11, "turn-item.updated", json!({"id": "c1", "runId": "r2", "type": "command_execution",
                "status": "running", "input": "npm test\n--watch", "aggregatedOutput": "line one\nline two",
                "startedAt": "2026-11-15T10:02:00.000Z"})),
            event(12, "turn-item.updated", json!({"id": "c1", "runId": "r2", "type": "command_execution",
                "status": "completed", "exitCode": 0, "input": "npm test\n--watch",
                "aggregatedOutput": "line one\nline two\nok", "startedAt": "2026-11-15T10:02:00.000Z",
                "completedAt": "2026-11-15T10:02:03.000Z"})),
            event(13, "turn-item.updated", json!({"id": "c1", "runId": "r2", "type": "command_execution",
                "status": "completed", "exitCode": 0, "input": "npm test\n--watch",
                "aggregatedOutput": "line one\nline two\nok", "startedAt": "2026-11-15T10:02:00.000Z",
                "completedAt": "2026-11-15T10:02:03.000Z"})),
            event(14, "turn-item.updated", json!({"id": "a1", "runId": "r2", "type": "assistant_message",
                "status": "running", "text": "Hi"})),
            event(15, "turn-item.updated", json!({"id": "a1", "runId": "r2", "type": "assistant_message",
                "status": "completed", "text": "Hi there"})),
            event(16, "turn-item.updated", json!({"id": "n1", "runId": "r2", "type": "notification"})),
            event(17, "runtime-request.updated", json!({"id": "req-9", "status": "pending"})),
            event(18, "turn-item.updated", json!({"id": "ap1", "runId": "r2", "type": "approval_request",
                "requestId": "req-9", "requestKind": "command", "prompt": "rm -rf build", "status": "waiting",
                "options": [{"decision": "accept", "label": "Approve"}]})),
            event(19, "runtime-request.updated", json!({"id": "req-9", "status": "resolved"})),
            event(20, "provider-turn.updated", json!({"id": "pt1", "runAttemptId": "a2", "status": "running",
                "turnTokenUsage": {"usageStatus": "complete", "inputTokens": 1, "outputTokens": 1}})),
            event(21, "provider-turn.updated", json!({"id": "pt1", "runAttemptId": "a2", "status": "completed",
                "turnTokenUsage": {"usageStatus": "complete", "inputTokens": 100, "cachedInputTokens": 30,
                    "cacheCreationTokens": 10, "outputTokens": 20, "reasoningTokens": 5}})),
            event(22, "checkpoint.captured", json!({"id": "cp1"})),
            event(23, "run.updated", json!({"id": "r3", "ordinal": 3, "status": "interrupted"})),
            event(24, "run.updated", json!({"id": "r3", "ordinal": 3, "status": "rolled_back"})),
            event(25, "thread.metadata-updated", json!({"id": "thread-1", "title": "Renamed",
                "runtimeMode": "full-access", "branch": "main", "worktreePath": null})),
            event(26, "thread.pull-request-link-updated", json!({"host": "github", "repository": "o/r",
                "number": 7})),
            event(27, "thread.pull-request-link-updated", json!({"host": "github", "repository": "o/r",
                "number": 8, "watch": {}})),
            event(28, "thread.pull-request-link-updated", json!({"host": "github", "repository": "o/r",
                "number": 7, "watch": {}})),
            event(29, "run.updated", json!({"id": "r2", "ordinal": 2, "status": "completed",
                "completedAt": "2026-11-15T10:03:00.000Z"})),
            event(30, "turn-item.updated", json!({"id": "late", "runId": "r3", "type": "assistant_message",
                "status": "running", "text": "after the revert"})),
            event(31, "run.updated", json!({"id": "r2", "ordinal": 2, "status": "completed"})),
        ],
    );
    let seen = until_sequence(&fake, &mut events, 32).await;
    let known = |event: &&AgentEvent| !matches!(event, AgentEvent::ActivityChanged { .. });
    let mut seen = json!(seen.iter().filter(known).collect::<Vec<_>>());
    for told in seen.as_array_mut().unwrap() {
        for turn in told
            .pointer_mut("/TurnsChanged/turns")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            *turn = turn["number"].take();
        }
    }
    assert_eq!(
        seen,
        json!([
            {"TurnsChanged":{"turns":[1]}},
            {"TurnCompleted":{"turn":1,"checkpoint":"1"}},
            {"TurnsChanged":{"turns":[2]}},
            {"TurnStarted":{"turn":2}},
            {"ItemStarted":{"turn":2,"item":1,"kind":"CommandExecution",
                "detail":{"Tool":{"name":"bash","target":"npm test",
                    "used":{"action":"Command","program":"npm"}}},"at_ms":1794736920000_u64}},
            {"ContentDelta":{"item":1,"delta":"line one\nline two"}},
            {"ContentDelta":{"item":1,"delta":"\nok"}},
            {"ItemCompleted":{"turn":2,"item":1,"kind":"CommandExecution",
                "text":"line one\nline two\nok","status":"Completed","duration_ms":3000,
                "at_ms":1794736923000_u64}},
            {"ItemStarted":{"turn":2,"item":2,"kind":"AssistantMessage","detail":"None"}},
            {"ContentDelta":{"item":2,"delta":"Hi"}},
            {"ContentDelta":{"item":2,"delta":" there"}},
            {"ItemCompleted":{"turn":2,"item":2,"kind":"AssistantMessage",
                "text":"Hi there","status":"Completed","duration_ms":null}},
            {"ItemStarted":{"turn":2,"item":3,"kind":"ApprovalRequest","detail":{"Request":{"request":"req-9"}}}},
            {"RequestOpened":{"request":{"id":"req-9","turn":2,"request":{"Approval":{
                "kind":"command","prompt":"rm -rf build","reason":null,
                "options":[{"decision":"accept","label":"Approve","warning":null}]}}}}},
            {"RequestResolved":{"request":"req-9"}},
            {"ModelRequestCompleted":{"turn":2,"usage":{"input":60,"output":20,
                "cache_read":30,"cache_write":10,"reasoning":5}}},
            {"TurnsChanged":{}},
            {"TurnsChanged":{"turns":[3]}},
            {"TurnAborted":{"turn":3,"checkpoint":"3"}},
            {"TurnsChanged":{"order":[1, 2]}},
            "RolledBack", "ThreadChanged", "ThreadChanged", "ThreadChanged", "ThreadChanged",
            {"TurnsChanged":{"turns":[2]}},
            {"TurnCompleted":{"turn":2,"checkpoint":"2"}},
            {"TurnsChanged":{"turns":[2]}}
        ])
    );
    assert_eq!(thread.title(), "Renamed");
    let watched = thread.snapshot().activity.background.into_iter();
    let watched: Vec<_> = watched.filter_map(|task| task.label).collect();
    let watching = [7, 8].map(|number| format!("Watching pull request #{number}"));
    assert_eq!(watched, watching);
}

#[tokio::test]
async fn only_a_prompt_and_no_streamed_reply_tells_that_turns_changed() {
    let (fake, thread) = follow(
        projection(json!({"runs": [run("r1", 1, "running", "m1")]})),
        0,
    )
    .await;
    let (_, mut events) = thread.subscribe();
    let message =
        |id: &str, role: &str, text: String| json!({"id": id, "role": role, "text": text});
    let mut pieces: Vec<Value> = (1..=50)
        .map(|n| {
            event(
                n,
                "message.updated",
                message("a1", "assistant", "word ".repeat(n as usize)),
            )
        })
        .collect();
    pieces.push(event(
        51,
        "message.updated",
        message("m1", "user", "go".to_owned()),
    ));
    fake.push(SUBSCRIBE, pieces);
    let seen = until_sequence(&fake, &mut events, 52).await;
    let turns = thread.turns();
    assert_eq!(turns[0].prompt, "go");
    assert_eq!(seen, [AgentEvent::TurnsChanged { turns, order: None }]);
}

#[tokio::test]
async fn the_end_of_a_turn_tells_that_turn_alone_with_the_totals_of_its_checkpoint() {
    let runs: Vec<_> = (1..=40)
        .map(|n| {
            let status = if n == 40 { "running" } else { "completed" };
            run(&format!("r{n}"), n, status, &format!("m{n}"))
        })
        .collect();
    let (fake, thread) = follow(projection(json!({"runs": runs})), 0).await;
    let (_, mut events) = thread.subscribe();
    let files: Vec<_> = (0..200)
        .map(|n| json!({"path": format!("src/file-{n}.rs"), "kind": "modified", "additions": 1, "deletions": 0}))
        .collect();
    fake.push(
        SUBSCRIBE,
        vec![
            event(1, "run.updated", run("r40", 40, "completed", "m40")),
            event(
                2,
                "checkpoint.captured",
                json!({"id": "cp40", "runId": "r40", "appRunOrdinal": 40, "status": "ready",
                    "files": files, "filesTotal": {"count": 350, "additions": 900, "deletions": 7}}),
            ),
        ],
    );
    let seen = until_sequence(&fake, &mut events, 3).await;
    let sent: usize = seen
        .iter()
        .map(|event| json!(event).to_string().len())
        .sum();
    assert!(sent < 1_000, "{sent} bytes tell the end of one turn");
    let [
        _,
        AgentEvent::TurnCompleted { .. },
        AgentEvent::TurnsChanged { turns, order: None },
    ] = &seen[..]
    else {
        panic!("{seen:?}")
    };
    let [turn] = &turns[..] else {
        panic!("{turns:?}")
    };
    assert_eq!(
        (turn.number, turn.files, turn.added, turn.removed),
        (40, 350, 900, 7)
    );
    let [(40, listed)] = &thread.turn_files()[..] else {
        panic!("one turn changed files")
    };
    assert_eq!(listed.len(), 200);
    assert_eq!(
        (&*listed[0].path, &*listed[0].kind, listed[0].added),
        ("src/file-0.rs", "modified", 1)
    );
}

pub(super) fn delta(sequence: u64, target: &str, id: &str, offset: usize, chunk: &str) -> Value {
    json!({"kind": "text-delta", "sequence": sequence, "target": target, "id": id,
        "offset": offset, "chunk": chunk, "occurredAt": "2026-11-15T10:00:05.000Z"})
}

fn with(mut delta: Value, more: Value) -> Value {
    for (key, value) in more.as_object().into_iter().flatten() {
        delta[key] = value.clone();
    }
    delta
}

pub(super) fn written(id: &str, kind: &str, text: &str) -> Value {
    let field = if kind == "proposed_plan" {
        "markdown"
    } else {
        "text"
    };
    json!({"id": id, "runId": "r", "type": kind, "status": "running", "streaming": true,
        field: text, "startedAt": "2026-11-15T10:00:00.000Z", "completedAt": null})
}

#[tokio::test]
async fn text_deltas_say_the_same_as_the_whole_texts_they_stand_for() {
    let start = projection(json!({
        "runs": [run("r", 1, "running", "m")],
        "messages": [{"id": "a", "role": "assistant", "text": "Grüß 👋", "streaming": true}],
        "turnItems": [written("a1", "assistant_message", "Grüß 👋"),
            written("t", "reasoning", "Hm"), written("p", "proposed_plan", "1. Read")],
    }));
    let done = |kind, id, text| {
        with(
            written(id, kind, text),
            json!({"status": "completed", "streaming": false,
                "completedAt": "2026-11-15T10:00:05.000Z"}),
        )
    };
    let whole = vec![
        event(
            1,
            "turn-item.updated",
            written("a1", "assistant_message", "Grüß 👋 Welt"),
        ),
        event(2, "turn-item.updated", written("t", "reasoning", "Hm, so")),
        event(
            3,
            "turn-item.updated",
            written("p", "proposed_plan", "1. Read\n2. Write"),
        ),
        event(4, "turn-item.updated", done("reasoning", "t", "Hm, so")),
        event(
            5,
            "turn-item.updated",
            done("assistant_message", "a1", "Grüß 👋 Welt!"),
        ),
    ];
    let deltas = vec![
        with(
            delta(1, "message", "a", 7, " Welt"),
            json!({"mirrorItemId": "a1"}),
        ),
        delta(2, "turn-item", "t", 2, ", so"),
        with(
            delta(3, "plan", "plan-1", 7, "\n2. Write"),
            json!({"mirrorItemId": "p"}),
        ),
        with(delta(4, "turn-item", "t", 6, ""), json!({"done": true})),
        with(
            delta(5, "message", "a", 12, "!"),
            json!({"mirrorItemId": "a1", "done": true}),
        ),
    ];
    let mut told = Vec::new();
    for sent in [whole, deltas] {
        let (fake, thread) = follow(start.clone(), 0).await;
        assert_eq!(fake.payloads(SUBSCRIBE)[0]["acceptTextDeltas"], true);
        let (_, mut events) = thread.subscribe();
        fake.push(SUBSCRIBE, sent);
        let seen = until_sequence(&fake, &mut events, 6).await;
        told.push((json!(seen), json!(thread.snapshot())));
    }
    assert_eq!(told[0].0.as_array().map(Vec::len), Some(6));
    assert_eq!(told[0], told[1]);
}

#[tokio::test]
async fn deltas_go_on_from_the_text_that_replaced_the_one_they_grew() {
    let start = projection(json!({
        "runs": [run("r", 1, "running", "m")],
        "turnItems": [written("a1", "assistant_message", "Gr")],
    }));
    let (fake, thread) = follow(start, 0).await;
    let (_, mut events) = thread.subscribe();
    let sent = vec![
        delta(1, "turn-item", "a1", 2, "üß 👋"),
        delta(2, "turn-item", "a1", 7, "!"),
        event(
            3,
            "turn-item.updated",
            written("a1", "assistant_message", "Hi there friend"),
        ),
        delta(4, "turn-item", "a1", 8, ", you"),
        delta(5, "turn-item", "a1", 9, "all"),
        delta(6, "turn-item", "a1", 12, "!"),
    ];
    fake.push(SUBSCRIBE, sent);
    until_sequence(&fake, &mut events, 7).await;
    assert_eq!(thread.snapshot().transcript[0].text, "Hi there,all!");
    assert_eq!(fake.payloads(SUBSCRIBE).len(), 1);
}

#[tokio::test]
async fn a_delta_that_does_not_fit_the_text_reads_the_thread_again_without_deltas() {
    let texts = std::sync::atomic::AtomicUsize::new(0);
    let fake = Fake::start(move |tag, _, id| match tag {
        SUBSCRIBE => {
            let read = texts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let text = ["Hi", "Hi there, all"][read.min(1)];
            let projection = projection(json!({"runs": [run("r", 1, "running", "m")],
                "turnItems": [written("a1", "assistant_message", text)]}));
            let sequence = read * 5;
            vec![chunk(
                id,
                vec![json!({"kind": "snapshot", "snapshotSequence": sequence,
                "projection": projection})],
            )]
        }
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let thread = attach(&fake).await;
    let (_, mut events) = thread.subscribe();
    fake.push(SUBSCRIBE, vec![delta(1, "turn-item", "a1", 9, " all")]);
    assert!(
        within("the end of the old events", events.recv())
            .await
            .is_none()
    );
    assert_eq!(thread.snapshot().transcript[0].text, "Hi there, all");
    let asked: Vec<Value> = fake
        .payloads(SUBSCRIBE)
        .iter()
        .map(|payload| payload["acceptTextDeltas"].clone())
        .collect();
    assert_eq!(asked, [true, false]);
}

#[tokio::test]
async fn approval_opens_once_regardless_of_which_id_arrives_last() {
    for late_id in [false, true] {
        let (fake, thread) =
            follow(projection(json!({"runs":[run("r",2,"running","m")]})), 0).await;
        let (_, mut events) = thread.subscribe();
        let mut item = json!({"id":"ap","runId":"r","type":"approval_request","requestKind":"command","prompt":"ls",
            "options":[{"decision":"accept","label":"Approve"},
                {"decision":"acceptAlways","label":"Always","scope":"project"}]});
        if !late_id {
            item["requestId"] = json!("q");
        }
        let first = event(1, "turn-item.updated", item.clone());
        item["requestId"] = json!("q");
        fake.push(
            SUBSCRIBE,
            vec![
                first,
                event(
                    2,
                    "runtime-request.updated",
                    json!({"id":"q","status":"pending"}),
                ),
                event(3, "turn-item.updated", item),
                event(
                    4,
                    "runtime-request.updated",
                    json!({"id":"q","status":"resolved"}),
                ),
            ],
        );
        let seen = until_sequence(&fake, &mut events, 5).await;
        let mut expected = vec![
            json!({"ItemStarted":{"turn":2,"item":1,"kind":"ApprovalRequest",
            "detail":{"Request":{"request":if late_id {""} else {"q"}}}}}),
        ];
        if late_id {
            expected.push(json!({"ItemUpdated":{"item":1,"detail":{"Request":{"request":"q"}}}}));
        }
        expected.extend([
            json!({"RequestOpened":{"request":{"id":"q","turn":2,"request":{"Approval":{
                "kind":"command","prompt":"ls","reason":null,
                "options":[{"decision":"accept","label":"Approve","warning":null},
                    {"decision":"acceptAlways","label":"Always","warning":null,"scope":"project"}]}}}}}),
            json!({"RequestResolved":{"request":"q"}}),
        ]);
        assert_eq!(json!(seen), json!(expected));
    }
}

#[tokio::test]
async fn pending_approval_keeps_its_place_between_messages() {
    let (_fake,thread)=follow(projection(json!({
        "runtimeRequests":[{"id":"q","status":"pending"}],
        "turnItems":[
            {"id":"a","type":"assistant_message","messageId":"msg-42","text":"First"},
            {"id":"p","type":"approval_request","requestId":"q","requestKind":"command","prompt":"ls"},
            {"id":"b","type":"assistant_message","text":"Last"}
        ]
    })),1).await;
    let snapshot = thread.snapshot();
    let items = &snapshot.transcript;
    assert_eq!(items.len(), 3);
    assert_eq!(
        items[0].detail,
        ItemDetail::Message {
            message_id: "msg-42".into()
        }
    );
    assert_eq!(items[1].kind, ItemKind::ApprovalRequest);
    assert_eq!(
        items[1].detail,
        ItemDetail::Request {
            request: snapshot.requests[0].id.clone()
        }
    );
    assert_eq!(items[2].kind, ItemKind::AssistantMessage);
}

#[tokio::test]
async fn stopped_commands_steers_and_notices_match_their_live_updates() {
    let (fake,thread)=follow(projection(json!({
        "runs":[run("r",2,"running","m")],
        "turnItems":[
            {"id":"a","runId":"r","type":"command_execution","status":"interrupted"},
            {"id":"s","runId":"r","type":"user_message","status":"pending","inputIntent":"steer","text":"Hi"},
            {"id":"w","runId":"r","type":"system_notice","status":"completed","level":"warning","message":"Rate limit"}
        ]
    })),0).await;
    let (snapshot, mut events) = thread.subscribe();
    let initial = snapshot.transcript;
    let steer = |waiting| ItemDetail::Steer {
        waiting,
        promoted: false,
    };
    assert_eq!(initial[0].status, Some(ItemStatus::Stopped));
    assert_eq!(initial[1].detail, steer(true));
    let notice = ItemDetail::Notice {
        warning: true,
        sign_in: None,
    };
    assert_eq!(initial[2].detail, notice);
    assert_eq!(initial[2].text, "Rate limit");
    fake.push(SUBSCRIBE,vec![
        event(1,"turn-item.updated",json!({"id":"c","runId":"r","type":"command_execution","status":"cancelled","input":"npm test"})),
        event(2,"turn-item.updated",json!({"id":"s","runId":"r","type":"user_message","status":"completed","inputIntent":"steer","text":"Hi"})),
        event(3,"turn-item.updated",json!({"id":"i","runId":"r","type":"system_notice","status":"completed","level":"info","message":"Resumed"})),
    ]);
    let seen = until_sequence(&fake, &mut events, 4).await;
    let done = |item, kind: &str, text: &str, status: &str| {
        json!({"ItemCompleted":{"turn":2,"item":item,"kind":kind,
        "text":text,"status":status,"duration_ms":null}})
    };
    assert_eq!(
        json!(seen),
        json!([
            {"ItemStarted":{"turn":2,"item":4,"kind":"CommandExecution","detail":{"Tool":{"name":"bash","target":"npm test",
                    "used":{"action":"Command","program":"npm"}}}}},
            done(4,"CommandExecution","","Stopped"),
            {"ItemUpdated":{"item":2,"detail":steer(false)}},
            done(2,"UserMessage","Hi","Completed"),
            {"ItemStarted":{"turn":2,"item":5,"kind":"SystemNotice","detail":{"Notice":{"warning":false}}}},
            {"ContentDelta":{"item":5,"delta":"Resumed"}},
            done(5,"SystemNotice","Resumed","Completed")
        ])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn commands_name_the_request_queued_turn_or_message_they_act_on() {
    let (fake, thread) = follow(
        projection(json!({
            "runs": [run("r6", 6, "running", "m6"), run("r7", 7, "queued", "m-q")],
            "runtimeRequests": [{"id": "req-1", "status": "pending"}, {"id": "req-2", "status": "pending"}],
            "turnItems": [
                {"id": "ap1", "runId": "r6", "type": "approval_request", "requestId": "req-1",
                 "requestKind": "command", "prompt": "ls", "options": [{"decision": "accept", "label": "Approve"}]},
                {"id": "ui1", "runId": "r6", "type": "user_input_request", "requestId": "req-2",
                 "questions": [
                     {"id": "scope", "header": "Scope", "question": "Which?", "options": [], "multiSelect": false},
                     {"id": "tags", "header": "Tags", "question": "Any?", "options": [], "multiSelect": true},
                     {"id": "labels", "header": "Labels", "question": "Which?", "options": [], "multiSelect": true},
                 ]},
            ],
        })),
        1,
    )
    .await;
    thread
        .send_with("later", false, Default::default())
        .await
        .unwrap();
    assert_eq!(
        command(&fake),
        json!({"type": "message.dispatch", "threadId": "thread-1", "text": "later",
            "attachments": [], "createdBy": "user", "creationSource": "web",
            "dispatchMode": {"type": "queue_after_active"}})
    );
    thread
        .send_with("now", true, Default::default())
        .await
        .unwrap();
    let sent = command(&fake);
    assert_eq!(sent["dispatchMode"], json!({"type": "start_immediately"}));
    assert_eq!(sent["deliveryIntent"], "steer");
    thread.forward(ThreadCall::Visit).await.unwrap();
    let mut visit = command(&fake);
    let at = visit.as_object_mut().unwrap().remove("visitedAt").unwrap();
    assert!(crate::t3::millis(&at).is_some());
    assert_eq!(
        visit,
        json!({"type":"thread.visit","threadId":"thread-1","opened":true})
    );
    thread.stop().await.unwrap();
    assert_eq!(
        command(&fake),
        json!({"type": "thread.stop", "threadId": "thread-1"})
    );

    thread
        .forward(ThreadCall::Respond {
            request: "req-1".into(),
            decision: "accept".into(),
        })
        .await
        .unwrap();
    assert_eq!(
        command(&fake),
        json!({"type": "runtime-request.respond", "threadId": "thread-1", "requestId": "req-1",
            "decision": "accept"})
    );
    thread
        .answer(
            &RequestId("req-2".to_owned()),
            &[
                ("scope".to_owned(), vec!["docs".to_owned()]),
                ("tags".to_owned(), vec!["a".to_owned()]),
                ("labels".into(), vec!["a".into(), "b".into()]),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        command(&fake)["answers"],
        json!({"scope": "docs", "tags": ["a"], "labels": ["a","b"]})
    );
    thread
        .forward(ThreadCall::Dismiss("req-2".into()))
        .await
        .unwrap();
    assert_eq!(
        command(&fake),
        json!({"type": "thread.user-input.dismiss", "threadId": "thread-1", "requestId": "req-2"})
    );

    thread.send_queued_now(7).await.unwrap();
    assert_eq!(
        command(&fake),
        json!({"type": "queued-message.promote-to-steer", "threadId": "thread-1",
            "queuedRunId": "r7", "targetRunId": "r6"})
    );
    let missing = thread.edit_queued(8, "x").await.unwrap_err();
    assert_eq!(missing, "Turn 8 is not queued.");

    let (fake, thread) = follow(
        projection(json!({"runs": [run("r7", 7, "queued", "m-q")]})),
        1,
    )
    .await;
    thread.send_queued_now(7).await.unwrap();
    assert_eq!(
        command(&fake),
        json!({"type": "queued-run.start", "threadId": "thread-1", "runId": "r7"})
    );
    thread
        .send_with("go", false, Default::default())
        .await
        .unwrap();
    let sent = command(&fake);
    assert_eq!(sent["dispatchMode"], json!({"type": "start_immediately"}));
    assert_eq!(sent["deliveryIntent"], "auto");
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_and_branch_reach_t3_and_show_in_the_thread() {
    let (fake, thread) = follow(projection(json!({})), 1).await;
    assert_eq!(thread.title(), "Build it");
    assert_eq!(
        thread.model(),
        Some(ModelChoice {
            instance: "scripted".to_owned(),
            model: "scripted".to_owned(),
            options: Vec::new(),
        })
    );
    assert_eq!(thread.permissions(), Some(Permissions::FullAccess));
    let (_, mut events) = thread.subscribe();
    thread
        .set_permissions(Permissions::Supervised)
        .await
        .unwrap();
    assert_eq!(
        command(&fake),
        json!({"type": "thread.runtime-mode.set", "threadId": "thread-1", "runtimeMode": "approval-required"})
    );
    let model = ModelChoice {
        instance: "scripted".to_owned(),
        model: "other".to_owned(),
        options: vec![(
            "effort".to_owned(),
            crate::OptionValue::Text("high".to_owned()),
        )],
    };
    thread.set_model(&model).await.unwrap();
    assert_eq!(
        command(&fake)["modelSelection"],
        json!({
            "instanceId": "scripted", "model": "other", "options": [{"id": "effort", "value": "high"}],
        })
    );
    fake.push(SUBSCRIBE, vec![event(2, "thread.model-selection-updated", json!({
        "id": "thread-1", "title": "Build it", "branch": "main", "worktreePath": null,
        "runtimeMode": "approval-required",
        "modelSelection": {"instanceId": "scripted", "model": "other", "options": [{"id": "effort", "value": "high"}]},
    }))]);
    until_sequence(&fake, &mut events, 3).await;
    assert_eq!(thread.model(), Some(model));
    assert_eq!(thread.permissions(), Some(Permissions::Supervised));

    thread.git().status().await.unwrap();
    assert_eq!(
        fake.payloads("vcs.refreshStatus"),
        vec![json!({"cwd": "/repo"})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_whose_run_was_reverted_is_ended_and_a_running_one_is_not() {
    let (_fake, thread) = follow(
        projection(json!({
            "runs": [run("r1", 1, "rolled_back", "m1"), run("r2", 2, "running", "m2")],
            "turnItems": [
                {"id": "a1", "runId": "r1", "type": "assistant_message", "text": "withdrawn"},
                {"id": "a2", "runId": "r2", "type": "assistant_message", "text": "so far"},
            ],
        })),
        1,
    )
    .await;
    assert_eq!(thread.reply_to("m1"), Some((true, String::new())));
    assert_eq!(thread.reply_to("m2"), Some((false, "so far".to_owned())));
}

#[tokio::test(flavor = "multi_thread")]
async fn server_tab_commands_keep_the_tab_identity_and_a_failed_refresh_retries() {
    use crate::{BrowserAdjust, BrowserLook, BrowserViewport};
    let lists = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = lists.clone();
    let (fake, thread) = follow_answering(projection(json!({})), 1, move |tag, _, id| match tag {
        "preview.list" => match counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
            0 => vec![ok(id, json!({"sessions": [{"tabId": "tab-1", "runtime": "server", "navStatus": {"_tag": "Idle"}}]}))],
            1 => vec![fail(id, json!("busy"))],
            _ => vec![ok(id, json!({"sessions": []}))],
        },
        "subscribePreviewEvents" => Vec::new(),
        "preview.open" => vec![ok(id, json!({"tabId":"tab-1","runtime":"server","navStatus":{"_tag":"Idle"}}))],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let viewport = BrowserViewport::Freeform {
        width: 800,
        height: 600,
    };
    let tab = thread
        .browser_open(
            Some("http://localhost/"),
            Some(&viewport),
            &BrowserLook {
                color_scheme: Some("dark".to_owned()),
                zoom_factor: Some(1.25),
            },
        )
        .await
        .unwrap()
        .tab;
    let adjust = BrowserAdjust {
        zoom_factor: Some(1.5),
        hard_reload: true,
        ..Default::default()
    };
    thread
        .forward(ThreadCall::BrowserAdjust {
            tab: tab.clone(),
            adjust,
        })
        .await
        .unwrap();
    thread
        .forward(ThreadCall::BrowserResize {
            tab: tab.clone(),
            viewport: BrowserViewport::Fill,
        })
        .await
        .unwrap();
    let mut tabs = thread.browser_tabs().await.unwrap();
    thread.forward(ThreadCall::BrowserClose(tab)).await.unwrap();
    for (tag, expected) in [
        (
            "preview.open",
            json!({"threadId":"thread-1","runtime":"server","url":"http://localhost/",
            "viewport":{"_tag":"freeform","width":800,"height":600},
            "colorScheme":"dark","zoomFactor":1.25}),
        ),
        (
            "preview.adjust",
            json!({"threadId":"thread-1","tabId":"tab-1","zoomFactor":1.5,"hardReload":true}),
        ),
        (
            "preview.resize",
            json!({"threadId":"thread-1","tabId":"tab-1","viewport":{"_tag":"fill"}}),
        ),
        (
            "preview.close",
            json!({"threadId":"thread-1","tabId":"tab-1"}),
        ),
    ] {
        assert_eq!(fake.payloads(tag), [expected], "{tag}");
    }
    assert_eq!(tabs.current().len(), 1);

    fake.push(
        "subscribePreviewEvents",
        vec![json!({"threadId": "thread-1"})],
    );

    let closed = within("the list after T3 failed once", tabs.changed()).await;
    assert_eq!(closed, Some(Vec::new()));
}

#[tokio::test]
async fn handoff_commands_stay_on_the_open_thread_and_other_calls_are_refused() {
    use ThreadCall::*;
    let (fake, thread) = follow_answering(projection(json!({})), 1, |tag, _, id| {
        if tag != "threadHandoff.options" {
            return vec![ok(id, json!({}))];
        }
        vec![ok(
            id,
            json!({"options":[{"environmentId":"b","label":"Desk"}]}),
        )]
    })
    .await;
    let options = thread.forward(HandoffOptions).await.unwrap();
    assert_eq!(options[0]["environmentId"], "b");
    thread.forward(HandoffCancel).await.unwrap();
    thread.forward(HandoffAdopt).await.unwrap();
    for tag in [
        "threadHandoff.options",
        "threadHandoff.cancel",
        "threadHandoff.adopt",
    ] {
        assert_eq!(fake.payloads(tag), [json!({"threadId":"thread-1"})]);
    }
    thread.forward(LinkDecline("link".into())).await.unwrap();
    assert_eq!(
        fake.payloads("peerLinks.answerRequest"),
        [json!({"threadId":"thread-1","turnItemId":"link","answer":{"type":"decline"}})]
    );
    thread.forward(HandoffDecline("ask".into())).await.unwrap();
    assert_eq!(
        fake.payloads("threadHandoff.cancel")[1..],
        [json!({"threadId":"thread-1","turnItemId":"ask"})]
    );
    let _ = thread.handoff_start("b", None, Some("ask")).await;
    assert_eq!(
        fake.payloads("threadHandoff.start"),
        [json!({"threadId":"thread-1","environmentId":"b","turnItemId":"ask"})]
    );
    assert!(thread.forward(PreviewOpen(1234)).await.is_err());
}

#[tokio::test]
async fn terminal_commands_stay_in_the_worktree_and_only_close_discards_history() {
    let mut snapshot = projection(json!({}));
    snapshot["thread"]["worktreePath"] = json!("/checkout");
    let (fake, thread) = follow(snapshot, 1).await;
    for (wire, tag, mut expected) in [
        (
            json!({"terminal_open":{"terminal":"build","cols":80,"rows":24}}),
            "terminal.open",
            json!({"cwd":"/checkout","worktreePath":"/checkout","cols":80,"rows":24,
            "env":{"T3CODE_PROJECT_ROOT":"/repo","T3CODE_WORKTREE_PATH":"/checkout"}}),
        ),
        (
            json!({"terminal_write":{"terminal":"build","data":"pwd"}}),
            "terminal.write",
            json!({"data":"pwd"}),
        ),
        (
            json!({"terminal_resize":{"terminal":"build","cols":120,"rows":40}}),
            "terminal.resize",
            json!({"cols":120,"rows":40}),
        ),
        (
            json!({"terminal_clear":"build"}),
            "terminal.clear",
            json!({}),
        ),
        (
            json!({"terminal_close":"build"}),
            "terminal.close",
            json!({"deleteHistory":true}),
        ),
    ] {
        thread
            .forward(serde_json::from_value(wire).unwrap())
            .await
            .unwrap();
        expected["threadId"] = json!("thread-1");
        expected["terminalId"] = json!("build");
        assert_eq!(fake.payloads(tag), [expected], "{tag}");
    }
}

#[tokio::test]
async fn a_thread_lists_its_running_terminals_and_attaching_starts_none() {
    let (fake, thread) = follow_answering(projection(json!({})), 1, |tag, _, id| {
        let terminal = |thread: &str, terminal: &str, status: &str| {
            json!({"threadId": thread, "terminalId": terminal, "status": status})
        };
        vec![match tag {
            "subscribeTerminalMetadata" => super::fake_t3::chunk(
                id,
                vec![json!({"type": "snapshot", "terminals": [
                    terminal("thread-1", "term-1", "running"),
                    terminal("thread-1", "term-2", "exited"),
                    terminal("thread-2", "term-3", "running"),
                    terminal("thread-1", "term-4", "starting"),
                ]})],
            ),
            _ => ok(id, json!({})),
        }]
    })
    .await;
    assert_eq!(thread.terminals().await.unwrap(), ["term-1", "term-4"]);

    let _events = thread.terminal_events("term-1", 100, 30).await.unwrap();
    fake.received("terminal.attach", 1).await;
    assert_eq!(
        fake.payloads("terminal.attach"),
        [
            json!({"threadId": "thread-1", "terminalId": "term-1", "cols": 100, "rows": 30,
            "maxHistoryBytes": 524_288, "supportsSnapshotSequenceState": true})
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_late_answer_keeps_the_tools_someone_chose_in_t3_meanwhile() {
    let waiting = std::sync::Mutex::new(Vec::new());
    let answer = move |tag: &str, command: &Value, id: &str| {
        let mut waiting = waiting.lock().unwrap();
        waiting.push(id.to_owned());
        if tag == COMMAND && command["type"] == "thread.tool-overrides.set" {
            return Vec::new();
        }
        waiting.drain(..).map(|id| ok(&id, json!({}))).collect()
    };
    let (fake, thread) = follow_answering(projection(json!({})), 1, answer).await;
    let own = crate::thread_sets::from_t3(&json!({"mcpServers": {"wiki": true}}));
    let chosen = json!({"mcpServers": {"mail": true}, "skills": {}});
    let mut updated = projection(json!({}))["thread"].clone();
    updated["toolOverrides"] = chosen.clone();
    let later = async {
        fake.received(COMMAND, 1).await;
        fake.push(
            SUBSCRIBE,
            vec![event(2, "thread.tool-overrides-updated", updated)],
        );
        let shown = || crate::thread_sets::to_t3(&thread.tools()) == chosen;
        super::until("the tools chosen in T3".to_owned(), shown).await;
        thread.set_permissions(Permissions::FullAccess).await
    };
    let (set, answered) = tokio::join!(thread.set_tools(&own), later);
    set.unwrap();
    answered.unwrap();
    assert_eq!(crate::thread_sets::to_t3(&thread.tools()), chosen);
}
