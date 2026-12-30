use std::collections::HashMap;
use std::time::Duration;

use serde_json::{Value, json};

use super::fake_t3::{chunk, ok};
use super::thread::{follow_answering, projection};
use super::within;
use crate::t3::{Projection, millis};
use crate::thread::lineage::{LineageGroup, LineageRelation, derive};

const START: &str = "2026-11-15T10:00:00Z";
const END: &str = "2026-11-15T10:05:00Z";

#[test]
fn lineage_orders_relations_and_resolves_unlisted_titles() {
    use LineageGroup::*;
    use LineageRelation::*;
    let fork = json!({"id":"fork","title":"Fork","createdAt":START,"status":"completed",
        "forkedFrom":{"type":"run","threadId":"root"},"lineage":{"relationshipToParent":"fork"}});
    let shells = [
        json!({"id":"root","title":"Root","status":"idle"}),
        fork.clone(),
        json!({"id":"side","title":"Question","createdAt":END,"status":"running",
            "lineage":{"parentThreadId":"root","sideChat":true}}),
        json!({"id":"sub","title":"Subagent: /root/scout/read_docs","status":"running",
            "lineage":{"parentThreadId":"root","relationshipToParent":"subagent"}}),
    ];
    let root = Projection::from_snapshot(json!({
        "thread": shells[0], "providerSessions":[{"status":"running"}],
        "subagents":[{"id":"s","childThreadId":"sub","origin":"app_owned","status":"running","startedAt":START}],
        "contextTransfers":[{"sourceThreadId":"root","targetThreadId":"next","status":"resolved_native"}],
    }));
    assert_eq!(derive(&root, &shells, &HashMap::new()).unlisted, ["next"]);
    let titles = HashMap::from([
        ("next".into(), "Next".into()),
        ("root".into(), "Root".into()),
    ]);
    let family = derive(&root, &shells, &titles).lineage;
    assert_eq!((family.running, family.side_chats_running), (1, 1));
    assert!(family.can_disconnect && !family.can_merge && family.merge_target_title.is_none());
    let rows = family
        .rows
        .iter()
        .map(|r| {
            (
                r.thread.as_str(),
                r.relation,
                r.group,
                r.title.as_str(),
                r.status_label.as_str(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            ("side", SideChat, SideChats, "Question", "Running"),
            ("fork", Fork, Related, "Fork", "Done"),
            (
                "next",
                ContextTransfer,
                Related,
                "Next",
                "Resolved (native)"
            ),
            ("sub", Subagent, Active, "Read Docs", "Running"),
        ]
    );
    let sub = &family.rows[3];
    assert_eq!(sub.stop_subagent.as_deref(), Some("s"));
    assert_eq!(
        (sub.started_ms, sub.ended_ms),
        (millis(&json!(START)), None)
    );
    let fork = Projection::from_snapshot(
        json!({"thread":fork,"runs":[{"ordinal":1,"status":"completed"}]}),
    );
    for family in [
        derive(&fork, &shells, &HashMap::new()),
        derive(&fork, &[], &titles),
    ] {
        let view = family.lineage;
        assert!(view.can_merge && view.merge_ready && !view.can_disconnect);
        assert_eq!(view.merge_target_title.as_deref(), Some("Root"));
        assert_eq!(view.rows.len(), 1);
        assert!(view.rows[0].merge_target);
        assert_eq!(view.rows[0].relation, ParentThread);
    }
}

#[tokio::test]
async fn a_failed_parent_stop_logs_once_and_still_stops_the_child() {
    if std::env::var_os("RUN_STOP_TEST").is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["a_failed_parent_stop", "--nocapture"])
            .env("RUN_STOP_TEST", "1")
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stderr).unwrap().trim(),
            "meta: Could not stop the subagent run in its parent thread."
        );
        return;
    }
    let (fake, thread) = follow_answering(
        projection(json!({"subagents": [{"id":"s","runId":"r","origin":"app_owned","childThreadId":"child"}]})),
        1,
        |_, command, id| if command["type"] == "subagent.stop" {
            vec![super::fake_t3::fail(id, json!("private content"))]
        } else {
            vec![ok(id, json!({}))]
        },
    ).await;
    thread.stop_subagent("s").await.unwrap();
    assert_eq!(
        fake.payloads(super::thread::COMMAND)[1]["threadId"],
        "child"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fork_resolves_its_parent_and_targets_only_live_turns_and_attached_sessions() {
    let (fake, thread) = follow_answering(
        projection(json!({
            "thread": {"id":"thread-1","title":"Draft","lineage":{"parentThreadId":"t-root","relationshipToParent":"fork"}},
            "runs": [{"id":"r1","ordinal":1,"status":"completed"},{"id":"r2","ordinal":2,"status":"rolled_back"}],
            "subagents": [{"id": "sub-1", "threadId": "thread-1", "runId": "r1", "origin": "app_owned",
                           "childThreadId": "t-sub", "status": "running", "title": "Scout",
                           "prompt": "scout", "startedAt": "2026-11-15T10:06:00.000Z", "completedAt": null}],
            "providerSessions": [{"id": "ps-1", "status": "running"}, {"id": "ps-2", "status": "running"}],
        })),
        1,
        |tag, _, id| match tag {
            "orchestration.getThreadFamily" => vec![ok(id,json!({"threads":[]}))],
            "orchestration.getThreadTitles" => vec![ok(id,json!({"t-root":"Original"}))],
            "orchestration.subscribeShell" => vec![chunk(id,vec![json!({"snapshot":{"threads":[]}})])],
            _=>vec![ok(id,json!({}))],
        },
    ).await;
    let family = thread.lineage().await.unwrap();
    assert_eq!(family.merge_target_title.as_deref(), Some("Original"));
    assert_eq!(
        family
            .rows
            .iter()
            .find(|r| r.thread == "t-sub")
            .unwrap()
            .title,
        "Scout"
    );
    assert_eq!(
        fake.payloads("orchestration.getThreadTitles"),
        [json!({"threadIds":["t-root"]})]
    );
    let target = "thread-0123456789abcdef01234567";
    assert!(thread.fork(2, None).await.is_err());
    assert_eq!(thread.fork(1, Some(target.into())).await.unwrap(), target);
    let side = "thread-0123456789abcdef0123456a";
    assert_eq!(thread.side_chat(Some(side.into())).await.unwrap(), side);
    thread.merge_back().await.unwrap();
    thread.disconnect().await.unwrap();
    thread.stop_subagent("sub-1").await.unwrap();

    let sent: Vec<Value> = fake
        .payloads("orchestration.dispatchCommand")
        .into_iter()
        .map(|mut command| {
            command.as_object_mut().unwrap().remove("commandId");
            command
        })
        .collect();
    assert_eq!(
        sent,
        vec![
            json!({"type":"thread.fork","createdBy":"user","creationSource":"web",
                "sourceThreadId":"thread-1","targetThreadId":target,"title":"Draft fork",
                "sourcePoint":{"type":"run","runId":"r1"}}),
            json!({"type":"thread.fork","createdBy":"user","creationSource":"web",
                "sourceThreadId":"thread-1","targetThreadId":side,"title":"Side chat",
                "sourcePoint":{"type":"latest_stable"},"sideChat":true}),
            json!({"type": "thread.merge_back", "createdBy": "user", "creationSource": "web",
                   "sourceThreadId": "thread-1", "targetThreadId": "t-root",
                   "sourcePoint": {"type": "run", "runId": "r1"}}),
            json!({"type": "provider-session.detach", "threadId": "thread-1", "providerSessionId": "ps-1",
                   "reason": "client-requested"}),
            json!({"type": "provider-session.detach", "threadId": "thread-1", "providerSessionId": "ps-2",
                   "reason": "client-requested"}),
            json!({"type": "subagent.stop", "threadId": "thread-1", "runId": "r1", "subagentId": "sub-1"}),
            json!({"type": "thread.stop", "threadId": "t-sub"}),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_workflow_and_a_nested_subagent_stop_but_never_an_unrelated_thread() {
    let shells = json!({"threads": [
        {"id": "child", "status": "running", "lineage": {"parentThreadId": "thread-1", "relationshipToParent": "subagent"}},
        {"id": "deep", "status": "running", "lineage": {"parentThreadId": "child", "relationshipToParent": "subagent"}},
        {"id": "other", "status": "running", "lineage": {"parentThreadId": "elsewhere", "relationshipToParent": "subagent"}},
    ]});
    let (fake, thread) = follow_answering(
        projection(json!({
            "subagents": [{"id": "flow", "threadId": "thread-1", "runId": "r1", "status": "running",
                           "workflow": {"name": "Review", "phases": [], "agents": []}},
                          {"id": "bare", "threadId": "thread-1", "origin": "app_owned", "status": "running"}],
        })),
        1,
        move |tag, _, id| match tag {
            "orchestration.getThreadFamily" => vec![ok(id, shells.clone())],
            "orchestration.subscribeShell" => {
                vec![chunk(id, vec![json!({"snapshot": shells.clone()})])]
            }
            _ => vec![ok(id, json!({}))],
        },
    )
    .await;
    thread.stop_subagent("flow").await.unwrap();
    assert_eq!(
        fake.payloads("orchestration.stopWorkflow"),
        [json!({"threadId": "thread-1", "subagentId": "flow"})]
    );
    thread.stop_subagent("deep").await.unwrap();
    let refused = thread.stop_subagent("other").await.unwrap_err();
    assert_eq!(refused, "This subagent no longer exists.");
    let refused = thread.stop_subagent("bare").await.unwrap_err();
    assert_eq!(refused, "This subagent can no longer be stopped.");
    let sent = fake.payloads("orchestration.dispatchCommand");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["type"], "thread.stop");
    assert_eq!(sent[0]["threadId"], "deep");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_detaches_the_session_and_reads_its_provider_again() {
    let (fake, thread) = follow_answering(
        projection(json!({
            "thread": {"id": "thread-1", "providerInstanceId": "codex"},
            "providerSessions": [{"id": "ps-1", "status": "running"}],
        })),
        1,
        |_, _, id| vec![ok(id, json!({}))],
    )
    .await;
    thread.restart_session().await.unwrap();
    let sent = fake.payloads("orchestration.dispatchCommand");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["type"], "provider-session.detach");
    assert_eq!(sent[0]["providerSessionId"], "ps-1");
    let read = fake.payloads("server.refreshProviders");
    assert_eq!(read[0]["instanceId"], "codex");
    assert_eq!(read[0]["fresh"], true);
}

#[test]
fn a_running_subagent_is_listed_without_its_launcher_and_stops_only_with_a_target() {
    let native = |id: &str, parent: &str| {
        json!({"id":id,"parentNodeId":parent,"runId":"r1","childThreadId":null,"title":id,
            "origin":"provider_native","status":"running","startedAt":START})
    };
    let root = Projection::from_snapshot(json!({
        "thread": {"id":"root"},
        "runs":[{"id":"r1","status":"running"}],
        "subagents":[
            {"id":"gone","runId":"r1","childThreadId":"archived","origin":"app_owned","status":"completed"},
            native("kid", "gone"),
            native("ping", "pong"),
            native("pong", "ping"),
            {"id":"bare","runId":null,"childThreadId":null,"title":"bare","origin":"app_owned",
             "status":"running","startedAt":START},
            {"id":"bound","runId":"r1","childThreadId":null,"title":"bound","origin":"app_owned",
             "status":"running","startedAt":START},
        ],
    }));
    let rows = derive(&root, &[], &HashMap::new()).lineage.subagents;
    let mut read: Vec<_> = rows
        .iter()
        .map(|row| (row.title.as_str(), row.stop.as_deref()))
        .collect();
    read.sort_unstable();
    assert_eq!(
        read,
        [
            ("bare", None),
            ("bound", Some("bound")),
            ("kid", None),
            ("ping", None),
            ("pong", None),
        ]
    );
}

#[test]
fn a_later_record_wins_and_a_reverted_run_or_ended_workflow_keeps_nothing_running() {
    use crate::SubagentState::Stopped;
    let repeated = Projection::from_snapshot(json!({
        "thread": {"id":"root"},
        "subagents":[{"childThreadId":"child","status":"running","title":"Child"},
            {"childThreadId":"child","status":"rolled_back","title":"Child"}],
    }));
    let rows = derive(&repeated, &[], &HashMap::new()).lineage.rows;
    assert_eq!(rows[0].status.as_deref(), Some("interrupted"));
    let root = Projection::from_snapshot(json!({
        "thread": {"id":"root"},
        "runs":[{"id":"r1","status":"rolled_back"}],
        "subagents":[
            {"id":"u","runId":"r1","childThreadId":null,"title":"Undone",
             "origin":"provider_native","status":"completed"},
            {"id":"w","runId":null,"childThreadId":null,"origin":"provider_native",
             "status":"cancelled","workflow":{"name":"Review","phases":[],
                "agents":[{"index":0,"label":"Verify","state":"running"}]}},
        ],
    }));
    let rows = derive(&root, &[], &HashMap::new()).lineage.subagents;
    let read: Vec<_> = rows
        .iter()
        .map(|row| (row.title.as_str(), row.state))
        .collect();
    assert_eq!(read, [("Review", Stopped), ("Verify", Stopped)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lineage_watch_sleeps_through_the_changes_of_another_family() {
    const SHELL: &str = "orchestration.subscribeShell";
    let (fake, thread) = follow_answering(projection(json!({})), 1, |tag, _, id| match tag {
        SHELL => vec![chunk(id, vec![json!({"snapshot": {"threads": []}})])],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let mut changes = thread.lineage_changes().await.unwrap();
    within("the first family", changes.changed()).await.unwrap();
    let other = json!({"kind": "thread.updated", "thread": {"id": "other"}});
    fake.push(SHELL, vec![other]);
    let woken = tokio::time::timeout(Duration::from_millis(100), changes.changed()).await;
    assert!(woken.is_err());
}
