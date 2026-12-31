use std::pin::pin;

use futures_util::FutureExt as _;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, ok};
use super::thread::{COMMAND, SUBSCRIBE, command, run};
use super::within;
use crate::host::scheduled_tasks;
use crate::t3::{Client, SHELL};
use crate::{Outgoing, Thread};

const RUN_NOW: &str = "scheduledTasks.runNow";

async fn showing(threads: Value) -> (Fake, Client) {
    let shell = json!({"snapshot": {"projects": [], "threads": threads}});
    let fake = Fake::start(move |tag, _, id| match tag {
        SHELL => vec![chunk(id, vec![shell.clone()])],
        _ => vec![],
    })
    .await;
    let client = fake.client().await;
    (fake, client)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_waits_for_the_calls_under_way_and_later_calls_wait_behind_it() {
    let (_fake, client) = showing(json!([])).await;
    let under_way = client.using("work").await.unwrap();
    let mut moving = pin!(client.moving("work"));
    assert!(moving.as_mut().now_or_never().is_none());
    let mut later = pin!(client.using("work"));
    assert!(later.as_mut().now_or_never().is_none());
    client.using("other").await.unwrap();
    drop(under_way);
    let moving = within("the move", moving).await.unwrap();
    let moving = moving.expect("no thread is at work");
    assert!(later.as_mut().now_or_never().is_none());
    drop(moving);
    within("the later call", later).await.unwrap();

    let under_way = client.using("work").await.unwrap();
    {
        let mut given_up = pin!(client.moving("work"));
        assert!(given_up.as_mut().now_or_never().is_none());
    }
    within("a call", client.using("work")).await.unwrap();
    let mut moving = pin!(client.moving("work"));
    assert!(moving.as_mut().now_or_never().is_none());
    let mut later = pin!(client.using("work"));
    assert!(later.as_mut().now_or_never().is_none());
    client.close();
    let ended = |error: Option<String>| assert_eq!(error.unwrap(), "T3 closed the connection");
    ended(within("the call", later).await.err());
    ended(within("the move", moving).await.err());
    drop(under_way);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_home_moves_under_a_thread_at_work_and_calls_go_on() {
    let on = |instance: &str, more: Value| {
        let mut thread = json!({"id": "t", "providerInstanceId": instance,
            "modelSelection": {"instanceId": instance}});
        for (key, value) in more.as_object().unwrap() {
            thread[key] = value.clone();
        }
        thread
    };
    let running = json!({"activeRunId": "r"});
    for (thread, moves) in [
        (on("work", json!({})), true),
        (on("other", running.clone()), true),
        (on("work", running), false),
        (on("work", json!({"activityRunStatus": "preparing"})), false),
        (
            on(
                "work",
                json!({"pendingRuntimeRequest": {"kind": "command"}}),
            ),
            false,
        ),
        (
            on("work", json!({"pendingBackgroundTasks": [{"id": "b"}]})),
            false,
        ),
        (
            on(
                "other",
                json!({"activeRunId": "r", "modelSelection": {"instanceId": "work"}}),
            ),
            false,
        ),
    ] {
        let said = thread.to_string();
        let (_fake, client) = showing(json!([thread])).await;
        let moving = client.moving("work").await.unwrap();
        assert_eq!(moving.is_some(), moves, "{said}");
        drop(moving);
        within("a call", client.using("work")).await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_starts_nothing_on_its_instance_while_the_home_moves() {
    let mut projection = super::revert::records(json!("/w"));
    projection["thread"]["modelSelection"] = json!({"instanceId": "work", "model": "m"});
    let mut stopped = run("r7", 7, "failed", "m7");
    stopped["startedAt"] = Value::Null;
    stopped["workspacePreparation"] = json!({"type": "worktree"});
    let runs = projection["runs"].as_array_mut().unwrap();
    runs.extend([run("r6", 6, "queued", "m6"), stopped]);
    projection["turnItems"] = json!([{"id": "e7", "runId": "r7", "type": "error",
        "status": "failed", "failure": {"code": "workspace_preparation_failed", "message": "no"}}]);
    let snapshot = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": projection});
    let task = json!({"id": "task", "createdAt": "2026-01-01T00:00:00.000Z",
        "modelSelection": {"instanceId": "work"}});
    let (tasks, answer) = (json!({"tasks": [task]}), json!({"task": task}));
    let fake = Fake::start(move |tag, _, id| match tag {
        "scheduledTasks.subscribe" => vec![chunk(id, vec![tasks.clone()])],
        SHELL => vec![chunk(
            id,
            vec![json!({"snapshot": {"projects": [], "threads": []}})],
        )],
        SUBSCRIBE => vec![chunk(id, vec![snapshot.clone()])],
        _ => vec![ok(id, answer.clone())],
    })
    .await;
    let client = fake.client().await;
    let followed = Thread::follow(client.clone(), "thread-1".to_owned(), "/repo".to_owned());
    let thread = followed.await.unwrap();
    let other = crate::ModelChoice {
        instance: "work".to_owned(),
        model: "n".to_owned(),
        options: vec![],
    };
    let plain = Outgoing::default();
    let calls: [(_, BoxFuture<Result<(), String>>); 6] = [
        (
            "message.dispatch",
            thread.send_with("hello", false, &plain).boxed(),
        ),
        ("queued-run.start", thread.send_queued_now(6).boxed()),
        (
            "thread.model-selection.set",
            thread.set_model(&other).boxed(),
        ),
        (
            "checkpoint.rollback",
            thread.revert(4, true).map(|done| done.map(drop)).boxed(),
        ),
        ("prepared-run.retry", thread.retry_setup(7).boxed()),
        (
            RUN_NOW,
            scheduled_tasks::run_now(&client, &task, &|_| Ok(())).boxed(),
        ),
    ];
    let mut runs = 0;
    for (kind, mut call) in calls {
        let sent = fake.payloads(COMMAND).len();
        let moving = client.moving("work").await.unwrap();
        assert!(moving.is_some(), "{kind}");
        assert!(call.as_mut().now_or_never().is_none(), "{kind}");
        client.call("anything", json!({})).await.unwrap();
        assert_eq!(fake.payloads(COMMAND).len(), sent, "{kind}");
        assert_eq!(fake.payloads(kind).len(), runs, "{kind}");
        drop(moving);
        within(kind, call).await.unwrap();
        if kind == RUN_NOW {
            runs += 1;
            assert_eq!(fake.payloads(kind).len(), runs);
        } else {
            assert_eq!(command(&fake)["type"], kind);
        }
    }
    let unheld = client.dispatch(json!({"type": "message.dispatch"})).await;
    assert!(unheld.unwrap_err().contains("message.dispatch"));
    assert!(client.call(RUN_NOW, json!({"id": "task"})).await.is_err());
}

#[tokio::test]
async fn a_silent_t3_leaves_one_unknown_call_and_releases_the_instance() {
    let (fake, client) = showing(json!([])).await;
    tokio::time::pause();
    let using = client.using("provider").await.unwrap();
    let call = using.dispatch(json!({"type": "message.dispatch"}));
    let error = tokio::time::timeout(std::time::Duration::from_secs(600), call)
        .await
        .expect("the call gives up")
        .unwrap_err();
    assert!(
        crate::remote::answer_lost(&error) && crate::remote::may_pass(&error),
        "{error}"
    );
    drop(using);
    tokio::time::resume();
    fake.received(COMMAND, 1).await;
    assert_eq!(client.waiting(), 0);
    assert!(client.moving("provider").await.unwrap().is_some());
    assert_eq!(fake.payloads(COMMAND).len(), 1);
}
