use std::collections::HashMap;

use serde_json::{Value, json};

use super::fake_t3::{chunk, ok};
use super::thread::{event, follow_answering, projection};
use super::within;
use crate::t3::{Projection, millis};
use crate::thread::lineage::{Group, Relation, derive};

const START: &str = "2026-11-15T10:00:00Z";
const END: &str = "2026-11-15T10:05:00Z";

#[test]
fn lineage_orders_relations_and_resolves_unlisted_titles() {
    use Group::*;
    use Relation::*;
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

#[test]
fn a_repeated_child_uses_the_latest_record_and_live_run() {
    let root = Projection::from_snapshot(json!({
        "thread":{"id":"root"},
        "subagents":[{"childThreadId":"child","status":"running"},
            {"childThreadId":"child","status":"rolled_back","id":"s","origin":"app_owned",
             "prompt":"x".repeat(100),"completedAt":START,"startedAt":START}]
    }));
    let row = |mut shell: Value| {
        shell["id"] = json!("child");
        let mut rows = derive(&root, &[shell], &HashMap::new()).lineage.rows;
        assert_eq!(rows.len(), 1);
        rows.remove(0)
    };
    assert_eq!(row(json!({"title":"/root//x"})).title, "/root//x");
    let old = row(json!({}));
    assert_eq!(old.title, format!("{}...", "x".repeat(77)));
    assert_eq!(old.status.as_deref(), Some("interrupted"));
    assert_eq!(old.stop_subagent, None);
    let live = row(json!({"activityRunStatus":"running","activityRunStartedAt":END}));
    assert_eq!(live.status_label, "Running");
    assert_eq!(
        (live.started_ms, live.ended_ms),
        (millis(&json!(END)), None)
    );
    assert_eq!(live.stop_subagent.as_deref(), Some("s"));
    let newer = row(
        json!({"latestRunId":"r2","status":"failed","latestRunRequestedAt":END,"latestRunStartedAt":END,"latestRunCompletedAt":END}),
    );
    assert!(newer.failed && newer.stop_subagent.is_none());
    assert_eq!(
        (newer.started_ms, newer.ended_ms),
        (millis(&json!(END)), millis(&json!(END)))
    );
    let queued = row(json!({"status":"queued","latestRunRequestedAt":END}));
    assert_eq!((queued.started_ms, queued.ended_ms), (None, None));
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
async fn lineage_watches_wake_for_a_change_of_the_thread_or_its_shell_and_stop_when_dropped() {
    let (fake, thread) = follow_answering(projection(json!({})), 1, |tag, _, id| match tag {
        "orchestration.subscribeShell" => Vec::new(),
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let mut changes = thread.lineage_changes().await.unwrap();
    fake.received("orchestration.subscribeShell", 1).await;
    fake.push(
        "orchestration.subscribeShell",
        vec![json!({"kind": "synchronized"})],
    );
    within("a shell change wakes the watch", changes.changed())
        .await
        .unwrap();
    let shell = fake.request_id("orchestration.subscribeShell");
    drop(changes);
    fake.interrupted(&shell).await;

    let (fake, thread) = follow_answering(projection(json!({})), 1, |tag, _, id| match tag {
        "orchestration.subscribeShell" => vec![chunk(id, vec![])],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let (mut first, mut second) = (
        thread.lineage_changes().await.unwrap(),
        thread.lineage_changes().await.unwrap(),
    );
    fake.push(
        "orchestration.subscribeThread",
        vec![event(
            2,
            "subagent.updated",
            json!({"id": "sub-1", "threadId": "thread-1", "status": "running"}),
        )],
    );
    within("both watches wake", async {
        first.changed().await.unwrap();
        second.changed().await.unwrap();
    })
    .await;
}
