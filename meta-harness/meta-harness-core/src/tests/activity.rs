use serde_json::{Value, json};

use super::fake_t3::ok;
use super::thread::{
    SUBSCRIBE, command, event, follow, follow_answering, projection, run, until_sequence,
};
use crate::event::AgentEvent;
use crate::{AttachmentKind, Media, RunPhase, ThreadActivity};

const STOPPED: &str = "2026-11-15T10:01:00.000Z";
const RESET: &str = "2026-11-15T15:00:00.000Z";

fn ended(id: &str, ordinal: u64, status: &str) -> Value {
    let mut run = run(id, ordinal, status, "m");
    run["completedAt"] = json!(STOPPED);
    run["rootNodeId"] = json!("root");
    run
}

fn labels(activity: &ThreadActivity) -> Value {
    activity
        .background
        .iter()
        .map(|task| json!([task.id, task.kind, task.label, task.awaited, task.needs_you]))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn work_that_outlives_its_turn_is_background_work_and_a_live_turns_own_work_is_not() {
    let (fake, thread) = follow(
        projection(json!({
            "runs": [ended("r1", 1, "completed"), run("r2", 2, "running", "m2")],
            "providerThreads": [{"id": "p", "pendingBackgroundTasks": [
                {"taskId": "t1", "kind": "command", "description": "bash -lc 'npm run dev'"},
                {"taskId": "t2", "kind": "monitor", "description": "Sign in", "awaited": true, "needsUserAction": true},
                {"taskId": "t3", "nativeItemId": "tool-3", "kind": "command", "description": "npm test"},
                {"taskId": "front", "kind": "command", "description": "own"},
                {"taskId": "t4", "nativeItemId": "front", "kind": "command", "description": "own"},
            ]}],
            "turnItems": [
                {"id": "a", "runId": "r1", "type": "subagent", "status": "running", "title": "/root/map_it",
                 "progress": "Reading", "childThreadId": "c", "startedAt": STOPPED},
                {"id": "b", "runId": "r1", "type": "command_execution", "status": "completed", "input": "ls"},
                {"id": "d", "runId": "r1", "type": "command_execution", "status": "running", "input": "npm test",
                 "nativeItemRef": {"nativeId": "tool-3"}},
                {"id": "f", "runId": "r2", "type": "command_execution", "status": "running", "input": "own",
                 "nativeItemRef": {"nativeId": "front"}},
            ],
        })),
        0,
    )
    .await;
    let (snapshot, mut events) = thread.subscribe();
    assert_eq!(
        labels(&snapshot.activity),
        json!([
            ["t1", "Command", "npm run dev", false, false],
            ["t2", "Monitor", "Sign in", true, true],
            ["t3", "Command", "npm test", false, false],
            ["a", "Subagent", "Map It", true, false],
        ])
    );
    let agent = &snapshot.activity.background[3];
    assert_eq!(agent.progress.as_deref(), Some("Reading"));
    assert_eq!(agent.thread.as_deref(), Some("c"));
    assert!(agent.started_ms.is_some());

    fake.push(
        SUBSCRIBE,
        vec![
            event(
                1,
                "turn-item.updated",
                json!({"id": "x", "runId": "r2", "type": "assistant_message",
                    "status": "running", "text": "Hi"}),
            ),
            event(
                2,
                "turn-item.updated",
                json!({"id": "a", "runId": "r1", "type": "subagent", "status": "completed",
                    "title": "/root/map_it", "childThreadId": "c"}),
            ),
            event(
                3,
                "provider-thread.updated",
                json!({"id": "p", "pendingBackgroundTasks": []}),
            ),
        ],
    );
    let told: Vec<_> = until_sequence(&fake, &mut events, 4)
        .await
        .into_iter()
        .filter_map(|event| match event {
            AgentEvent::ActivityChanged { activity } => Some(activity.background.len()),
            _ => None,
        })
        .collect();
    assert_eq!(told, [3, 1]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_at_its_usage_limit_offers_the_reset_and_forgets_it_once_another_turn_runs() {
    let limited = json!({"id": "e", "runId": "r1", "nodeId": "root", "type": "error", "status": "failed",
        "updatedAt": STOPPED, "failure": {"class": "usage_limit", "message": "Limit", "resetAt": RESET}});
    let mut records = projection(json!({
        "runs": [ended("r1", 1, "failed")],
        "turnItems": [limited],
    }));
    records["thread"]["limitRecovery"] =
        json!({"runId": "r1", "resetAt": RESET, "autoResume": true, "snooze": true});
    records["thread"]["snoozedUntil"] = json!(RESET);
    let (fake, thread) = follow(records, 0).await;
    let (snapshot, mut events) = thread.subscribe();
    let limit = snapshot.activity.limit.expect("the thread is at its limit");
    assert!(limit.schedulable && limit.snoozed);
    assert_eq!(limit.reset_ms, Some(1_794_754_800_000));
    assert_eq!(limit.resumes_ms, limit.reset_ms);
    assert_eq!(limit.items, [snapshot.transcript[0].id]);

    thread.recover_from_limit(Some(false), None).await.unwrap();
    assert_eq!(
        command(&fake),
        json!({"type": "thread.metadata.update", "threadId": "thread-1",
            "limitRecovery": {"runId": "r1", "resetAt": RESET, "autoResume": false}})
    );
    fake.push(
        SUBSCRIBE,
        vec![event(1, "run.created", run("r2", 2, "running", "m2"))],
    );
    let seen = until_sequence(&fake, &mut events, 2).await;
    assert!(seen.iter().any(|event| matches!(
        event,
        AgentEvent::ActivityChanged { activity } if activity.limit.is_none()
    )));
    assert!(thread.recover_from_limit(Some(true), None).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queued_turn_withdrawn_while_an_earlier_one_ran_is_not_the_latest() {
    for (withdrawn, listed) in [("2026-11-15T10:00:30.000Z", 0), (RESET, 1)] {
        let mut queued = ended("r2", 2, "cancelled");
        queued["startedAt"] = Value::Null;
        queued["completedAt"] = json!(withdrawn);
        let (_fake, thread) = follow(
            projection(json!({
                "runs": [queued, ended("r1", 1, "rolled_back")],
                "providerThreads": [{"id": "p", "pendingBackgroundTasks": [
                    {"taskId": "t", "kind": "command", "description": "npm test"},
                ]}],
            })),
            0,
        )
        .await;
        assert_eq!(thread.snapshot().activity.background.len(), listed);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reset_or_a_compaction_told_late_reaches_who_follows() {
    let message = |compacts: Value| {
        json!({"id": "u", "runId": "r2", "type": "user_message", "status": "completed",
            "text": "Go", "idleCompaction": compacts})
    };
    let failure = |reset: Value| {
        json!({"id": "e", "runId": "r1", "nodeId": "root", "type": "error", "status": "failed",
            "updatedAt": STOPPED, "failure": {"class": "usage_limit", "message": "Limit", "resetAt": reset}})
    };
    let (fake, thread) = follow(
        projection(json!({
            "runs": [ended("r1", 1, "failed")],
            "turnItems": [failure(Value::Null), message(Value::Null)],
        })),
        0,
    )
    .await;
    let (_, mut events) = thread.subscribe();
    fake.push(
        SUBSCRIBE,
        vec![
            event(1, "turn-item.updated", failure(json!(RESET))),
            event(2, "run.created", run("r2", 2, "running", "m2")),
            event(3, "turn-item.updated", message(json!("onReturn"))),
        ],
    );
    let told: Vec<_> = until_sequence(&fake, &mut events, 4)
        .await
        .into_iter()
        .filter_map(|event| match event {
            AgentEvent::ActivityChanged { activity } => Some((
                activity.limit.and_then(|limit| limit.reset_ms).is_some(),
                activity.phase,
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        told,
        [
            (true, None),
            (false, None),
            (false, Some(RunPhase::Compacting))
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_finished_message_that_gets_its_files_and_sizes_late_tells_who_follows() {
    let (fake, thread) = follow(
        projection(json!({"turnItems": [
            {"id": "a", "type": "assistant_message", "status": "completed", "text": "![](a.png)"},
        ]})),
        0,
    )
    .await;
    let (_, mut events) = thread.subscribe();
    let sized = json!({"id": "a", "type": "assistant_message", "status": "completed",
        "text": "![](a.png)", "mediaSizes": {"a.png": {"width": 20, "height": 10}}});
    fake.push(
        SUBSCRIBE,
        vec![
            event(1, "turn-item.updated", sized.clone()),
            event(2, "turn-item.updated", sized),
        ],
    );
    let told = json!(until_sequence(&fake, &mut events, 3).await);
    assert_eq!(told.as_array().map(Vec::len), Some(1), "{told}");
    assert_eq!(
        told[0]["ItemUpdated"]["attached"],
        json!(thread.snapshot().transcript[0].attached)
    );
    assert!(!thread.snapshot().transcript[0].attached.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_says_when_it_prepares_its_worktree_or_compacts_before_the_message() {
    let mut preparing = run("r1", 1, "preparing", "m");
    preparing["workspacePreparation"] = json!({"type": "worktree"});
    let message = json!({"id": "u", "runId": "r1", "type": "user_message", "status": "completed",
        "text": "/compact", "idleCompaction": "onReturn"});
    let done = json!({"id": "c", "runId": "r1", "type": "compaction", "status": "completed"});
    for (records, phase) in [
        (
            json!({"runs": [preparing]}),
            Some(RunPhase::PreparingWorktree),
        ),
        (
            json!({"runs": [run("r1", 1, "running", "m")], "turnItems": [message.clone()]}),
            Some(RunPhase::Compacting),
        ),
        (
            json!({"runs": [run("r1", 1, "running", "m")], "turnItems": [message, done]}),
            None,
        ),
    ] {
        let (_fake, thread) = follow(projection(records), 0).await;
        assert_eq!(thread.snapshot().activity.phase, phase);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_keeps_its_files_and_picture_sizes_and_media_come_from_the_threads_host() {
    let (fake, thread) = follow_answering(
        projection(json!({"turnItems": [
            {"id": "u", "type": "user_message", "status": "completed", "text": "See",
             "attachments": [
                 {"type": "image", "id": "i", "name": "a.png", "mimeType": "image/png", "sizeBytes": 3},
                 {"type": "hologram", "id": "h", "name": "b", "mimeType": "x/y", "sizeBytes": 4},
             ]},
            {"id": "a", "type": "assistant_message", "status": "completed", "text": "![](a.png)",
             "mediaSizes": {"a.png": {"width": 20, "height": 10}, "bad.png": {"width": 0, "height": 1}}},
        ]})),
        0,
        |_, _, id| vec![ok(id, json!({}))],
    )
    .await;
    let transcript = thread.snapshot().transcript;
    let kinds: Vec<_> = transcript[0]
        .attached
        .files
        .iter()
        .map(|file| file.kind)
        .collect();
    assert_eq!(kinds, [AttachmentKind::Image, AttachmentKind::File]);
    assert_eq!(
        json!(transcript[1].attached.sizes),
        json!([{"source": "a.png", "width": 20, "height": 10}])
    );
    for media in [
        Media::Attachment {
            id: "i".into(),
            name: "a.png".into(),
            mime_type: "image/png".into(),
        },
        Media::File("/repo/out/a.png".into()),
        Media::File("out/a.png".into()),
        Media::File("/tmp/a.png".into()),
    ] {
        assert!(thread.read_media(&media).await.is_err());
    }
    let asked: Vec<_> = fake
        .payloads("assets.createUrl")
        .into_iter()
        .map(|payload| payload["resource"].clone())
        .collect();
    assert_eq!(
        json!(asked),
        json!([
            {"_tag": "attachment", "attachmentId": "i", "fileName": "a.png", "mimeType": "image/png",
             "disposition": "inline"},
            {"_tag": "workspace-file", "threadId": "thread-1", "path": "out/a.png"},
            {"_tag": "workspace-file", "threadId": "thread-1", "path": "out/a.png"},
            {"_tag": "media-file", "threadId": "thread-1", "path": "/tmp/a.png"},
        ])
    );
}
