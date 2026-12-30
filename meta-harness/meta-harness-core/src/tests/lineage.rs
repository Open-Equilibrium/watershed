use std::collections::HashMap;
use std::time::Duration;

use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, ok};
use super::thread::{event, follow_answering, projection};
use super::within;
use crate::Thread;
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

#[tokio::test(flavor = "multi_thread")]
async fn lineage_watches_wake_for_their_own_family_only_and_share_one_stream() {
    const SHELL: &str = "orchestration.subscribeShell";
    let shell = |id: &str, root: &str, title: String| json!({"id": id, "title": title, "lineage": {"rootThreadId": root}});
    let updated = |thread: Value| json!({"kind": "thread.updated", "thread": thread});
    let threads = json!([
        shell("thread-1", "root", "Own".to_owned()),
        shell("sibling", "root", "Sibling".to_owned()),
        shell("other", "other", "Other".to_owned()),
        shell("partner", "elsewhere", "Partner".to_owned()),
    ]);
    let own = json!({"thread": {"id": "thread-1", "lineage": {"rootThreadId": "root"}},
        "contextTransfers": [{"sourceThreadId": "partner", "targetThreadId": "thread-1"}]});
    let fake = Fake::start(move |tag, _, id| match tag {
        SHELL => vec![chunk(id, vec![json!({"snapshot": {"threads": threads}})])],
        "orchestration.subscribeThread" => {
            let snapshot = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": projection(own.clone())});
            vec![chunk(id, vec![snapshot])]
        }
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let client = fake.client().await;
    let thread = Thread::follow(client.clone(), "thread-1".to_owned(), "/repo".to_owned());
    let thread = thread.await.unwrap();
    let (mut first, mut second) = (
        thread.lineage_changes().await.unwrap(),
        thread.lineage_changes().await.unwrap(),
    );
    for changes in [&mut first, &mut second] {
        within("the first family", changes.changed()).await.unwrap();
    }
    let busy = (0..50).map(|n| updated(shell("other", "other", format!("Step {n}"))));
    fake.push(SHELL, busy.collect());
    within("the other thread's changes", async {
        while crate::host::shell_snapshot(&client).await.unwrap()["snapshot"]["threads"][2]["title"]
            != "Step 49"
        {
            tokio::task::yield_now().await;
        }
    })
    .await;
    let woken = async {
        tokio::select! {
            _ = first.changed() => {}
            _ = second.changed() => {}
        }
    };
    let quiet = tokio::time::timeout(Duration::from_millis(100), woken).await;
    assert!(quiet.is_err(), "another family's change wakes nobody");
    for related in [
        shell("sibling", "root", "New".to_owned()),
        shell("partner", "elsewhere", "Renamed".to_owned()),
    ] {
        fake.push(SHELL, vec![updated(related)]);
        for changes in [&mut first, &mut second] {
            within("the related thread", changes.changed())
                .await
                .unwrap();
        }
    }
    fake.push(
        "orchestration.subscribeThread",
        vec![event(
            2,
            "subagent.updated",
            json!({"id": "sub-1", "threadId": "thread-1", "status": "running"}),
        )],
    );
    for changes in [&mut first, &mut second] {
        within("the own subagent", changes.changed()).await.unwrap();
    }
    drop(first);
    let related = shell("sibling", "root", "Newer".to_owned());
    fake.push(SHELL, vec![updated(related)]);
    within("the news of the watch that stays", second.changed())
        .await
        .unwrap();
    assert_eq!(fake.payloads(SHELL).len(), 1);
}

#[test]
fn subagents_nest_with_their_progress_and_leave_out_reverted_runs() {
    use crate::{SubagentAsk, SubagentState};
    let shells = [
        json!({"id":"root","title":"Root","branch":"main","status":"running"}),
        json!({"id":"scout","title":"Subagent: Scout","branch":"scout","status":"running",
            "activityRunStatus":"running","updatedAt":END,"creationSource":"mcp",
            "modelSelection":{"model":"claude-opus-5-5"},"pendingRuntimeRequest":{"kind":"command"},
            "lineage":{"parentThreadId":"root","relationshipToParent":"subagent"}}),
        json!({"id":"deep","title":"Read docs","branch":"main","status":"running",
            "activityRunStatus":"running","activityRunStartedAt":END,"creationSource":"mcp",
            "latestVisibleMessage":{"role":"assistant","text":"Reading the guide"},
            "lineage":{"parentThreadId":"scout","relationshipToParent":"subagent"}}),
        json!({"id":"side","title":"Question","status":"running",
            "lineage":{"parentThreadId":"root","sideChat":true,"relationshipToParent":"subagent"}}),
        json!({"id":"undone","title":"Undone","status":"completed",
            "lineage":{"parentThreadId":"root","relationshipToParent":"subagent"}}),
    ];
    let root = Projection::from_snapshot(json!({
        "thread": shells[0],
        "runs":[{"id":"r1","status":"rolled_back"},{"id":"r2","status":"running"}],
        "subagents":[
            {"id":"u","runId":"r1","childThreadId":"undone","origin":"app_owned","status":"completed"},
            {"id":"gone","runId":"r2","childThreadId":"archived","origin":"app_owned","status":"completed"},
            {"id":"old","runId":"r2","childThreadId":null,"origin":"provider_native","status":"completed",
             "title":"Check","startedAt":START,"completedAt":START,"result":"## Result\n- **All** `green`"},
            {"id":"s","runId":"r2","childThreadId":"scout","origin":"app_owned","status":"running",
             "startedAt":START,"progress":"Looking around"},
            {"id":"far","runId":"r2","childThreadId":null,"origin":"app_owned","status":"failed",
             "prompt":"Build it","result":"No space","startedAt":START,"completedAt":START,
             "remoteChild":{"environmentId":"e","threadId":"t","label":"studio"}},
        ],
    }));
    let rows = derive(&root, &shells, &HashMap::new()).lineage.subagents;
    let read: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                row.depth,
                row.title.as_str(),
                row.state,
                row.detail.as_deref(),
                row.stop.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            (
                0,
                "Scout",
                SubagentState::Running,
                Some("Looking around"),
                Some("s")
            ),
            (
                1,
                "Read docs",
                SubagentState::Running,
                Some("Reading the guide"),
                Some("deep")
            ),
            (0, "Build it", SubagentState::Failed, Some("No space"), None),
            (
                0,
                "Check",
                SubagentState::Done,
                Some("Result All green"),
                None
            ),
        ]
    );
    assert_eq!(rows[0].ask, Some(SubagentAsk::Approval));
    assert_eq!(rows[0].branch.as_deref(), Some("scout"));
    assert_eq!(rows[0].model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!((rows[0].children, rows[1].branch.clone()), (1, None));
    assert_eq!(rows[2].place.as_deref(), Some("studio"));
    assert_eq!(rows[2].place_environment.as_deref(), Some("e"));
    assert_eq!(rows[2].place_thread.as_deref(), Some("t"));
    assert_eq!(rows[2].thread, None);
    assert_eq!(rows[3].ended_ms, millis(&json!(START)));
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
fn a_workflow_lists_its_members_by_phase_and_ends_them_with_itself() {
    use crate::SubagentState::{Done, Stopped};
    let root = Projection::from_snapshot(json!({
        "thread": {"id":"root"},
        "subagents":[{"id":"w","runId":null,"childThreadId":null,"origin":"provider_native",
            "status":"cancelled","startedAt":START,"completedAt":END,
            "workflow":{"name":"Review","phases":[{"index":0,"title":"Find"}],"agents":[
                {"index":1,"label":"Verify","state":"running","phaseIndex":1,"startedAt":5},
                {"index":0,"label":"Search","state":"completed","phaseIndex":0,
                 "startedAt":5,"durationMs":7,"result":"Two bugs"}]}}],
    }));
    let rows = derive(&root, &[], &HashMap::new()).lineage.subagents;
    let read: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                row.title.as_str(),
                row.phase.as_deref(),
                row.state,
                row.ended_ms,
            )
        })
        .collect();
    let end = millis(&json!(END));
    assert_eq!(
        read,
        [
            ("Review", None, Stopped, end),
            ("Search", Some("Find"), Done, Some(12)),
            ("Verify", Some("Phase 2"), Stopped, end),
        ]
    );
    assert!(rows[0].workflow && rows[1].depth == 1);
}
