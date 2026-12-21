use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use super::fake_t3::{Fake, chunk, fail, ok};
use super::within;
use crate::event::{
    AgentEvent, ApprovalOption, ItemDetail, ItemId, ItemKind, ItemStatus, PendingRequest, Request,
    RequestId, TurnId, Usage,
};
use crate::thread::{Thread, ThreadEvent};
use crate::{ModelChoice, Permissions};

pub(super) const SUBSCRIBE: &str = "orchestration.subscribeThread";
const COMMAND: &str = "orchestration.dispatchCommand";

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
    Thread::follow(
        fake.client().await,
        "thread-1".to_owned(),
        "/repo".to_owned(),
    )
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
    events: &mut mpsc::Receiver<ThreadEvent>,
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

pub(super) fn command(fake: &Fake) -> Value {
    let mut command = fake.payloads(COMMAND).pop().expect("a command was sent");
    for id in ["commandId", "messageId"] {
        command.as_object_mut().unwrap().remove(id);
    }
    command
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
    let item = |id: &str| {
        ItemId(match id {
            "c1" => 1,
            "ap1" => 3,
            _ => 2,
        })
    };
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
                "number": 7, "title": "First"})),
            event(27, "thread.pull-request-link-updated", json!({"host": "github", "repository": "o/r",
                "number": 8, "title": "Second"})),
            event(28, "thread.pull-request-link-updated", json!({"host": "github", "repository": "o/r",
                "number": 7, "title": "Renamed PR"})),
            event(29, "run.updated", json!({"id": "r2", "ordinal": 2, "status": "completed",
                "completedAt": "2026-11-15T10:03:00.000Z"})),
            event(30, "turn-item.updated", json!({"id": "late", "runId": "r3", "type": "assistant_message",
                "status": "running", "text": "after the revert"})),
            event(31, "run.updated", json!({"id": "r2", "ordinal": 2, "status": "completed"})),
        ],
    );
    let seen = until_sequence(&fake, &mut events, 32).await;
    let request = PendingRequest {
        id: RequestId("req-9".to_owned()),
        turn: TurnId(2),
        request: Request::Approval {
            kind: "command".to_owned(),
            prompt: "rm -rf build".to_owned(),
            reason: None,
            options: vec![ApprovalOption {
                decision: "accept".to_owned(),
                label: "Approve".to_owned(),
                warning: None,
            }],
        },
    };
    let usage = Usage {
        input: 60,
        output: 20,
        cache_read: 30,
        cache_write: 10,
        reasoning: 5,
    };
    let started = |id: &str, kind: ItemKind, detail: ItemDetail| AgentEvent::ItemStarted {
        turn: TurnId(2),
        item: item(id),
        kind,
        detail,
    };
    let delta = |id: &str, text: &str| AgentEvent::ContentDelta {
        item: item(id),
        delta: text.to_owned(),
    };
    let completed = |id: &str, kind: ItemKind, text: &str, duration_ms: Option<u64>| {
        AgentEvent::ItemCompleted {
            turn: TurnId(2),
            item: item(id),
            kind,
            text: text.to_owned(),
            status: ItemStatus::Completed,
            duration_ms,
        }
    };
    assert_eq!(
        seen,
        vec![
            AgentEvent::TurnsChanged,
            AgentEvent::TurnCompleted {
                turn: TurnId(1),
                checkpoint: Some("1".to_owned())
            },
            AgentEvent::TurnStarted { turn: TurnId(2) },
            AgentEvent::TurnsChanged,
            started(
                "c1",
                ItemKind::CommandExecution,
                ItemDetail::Tool {
                    name: "bash".to_owned(),
                    target: "npm test".to_owned()
                }
            ),
            delta("c1", "line one\nline two"),
            delta("c1", "\nok"),
            completed(
                "c1",
                ItemKind::CommandExecution,
                "line one\nline two\nok",
                Some(3000)
            ),
            started("a1", ItemKind::AssistantMessage, ItemDetail::None),
            delta("a1", "Hi"),
            delta("a1", " there"),
            completed("a1", ItemKind::AssistantMessage, "Hi there", None),
            started(
                "ap1",
                ItemKind::ApprovalRequest,
                ItemDetail::Request {
                    request: RequestId("req-9".to_owned())
                }
            ),
            AgentEvent::RequestOpened { request },
            AgentEvent::RequestResolved {
                request: RequestId("req-9".to_owned())
            },
            AgentEvent::ModelRequestCompleted {
                turn: TurnId(2),
                usage,
            },
            AgentEvent::TurnsChanged,
            AgentEvent::TurnAborted {
                turn: TurnId(3),
                checkpoint: Some("3".to_owned())
            },
            AgentEvent::RolledBack,
            AgentEvent::ThreadChanged,
            AgentEvent::ThreadChanged,
            AgentEvent::ThreadChanged,
            AgentEvent::ThreadChanged,
            AgentEvent::TurnCompleted {
                turn: TurnId(2),
                checkpoint: Some("2".to_owned())
            },
        ]
    );
    assert_eq!(thread.title(), "Renamed");
    let pulls = thread.record()["thread"]["pullRequests"].clone();
    assert_eq!(pulls.as_array().map(Vec::len), Some(2));
    assert_eq!(pulls[0]["title"], "Renamed PR");
}

#[tokio::test]
async fn an_approval_item_that_arrives_before_its_request_opens_when_the_request_turns_pending() {
    let (fake, thread) = follow(
        projection(json!({"runs": [run("r2", 2, "running", "m2")]})),
        5,
    )
    .await;
    let (_, mut events) = thread.subscribe();
    fake.push(
        SUBSCRIBE,
        vec![
            event(6, "turn-item.updated", json!({"id": "ap2", "runId": "r2", "type": "approval_request",
                "requestId": "req-10", "requestKind": "command", "prompt": "rm -rf build", "status": "waiting",
                "options": [{"decision": "accept", "label": "Approve"}]})),
            event(7, "runtime-request.updated", json!({"id": "req-10", "status": "pending"})),
            event(8, "runtime-request.updated", json!({"id": "req-10", "status": "resolved"})),
        ],
    );
    let seen = until_sequence(&fake, &mut events, 9).await;
    let request = PendingRequest {
        id: RequestId("req-10".to_owned()),
        turn: TurnId(2),
        request: Request::Approval {
            kind: "command".to_owned(),
            prompt: "rm -rf build".to_owned(),
            reason: None,
            options: vec![ApprovalOption {
                decision: "accept".to_owned(),
                label: "Approve".to_owned(),
                warning: None,
            }],
        },
    };
    assert_eq!(
        seen,
        vec![
            AgentEvent::ItemStarted {
                turn: TurnId(2),
                item: ItemId(1),
                kind: ItemKind::ApprovalRequest,
                detail: ItemDetail::Request {
                    request: RequestId("req-10".to_owned())
                },
            },
            AgentEvent::RequestOpened { request },
            AgentEvent::RequestResolved {
                request: RequestId("req-10".to_owned())
            },
        ]
    );
}

#[tokio::test]
async fn an_approval_whose_request_id_arrives_after_the_request_is_pending_opens_then() {
    let (fake, thread) = follow(
        projection(json!({"runs": [run("r2", 2, "running", "m2")]})),
        5,
    )
    .await;
    let (_, mut events) = thread.subscribe();
    fake.push(
        SUBSCRIBE,
        vec![
            event(6, "turn-item.updated", json!({"id": "ap2", "runId": "r2", "type": "approval_request",
                "requestKind": "command", "prompt": "rm -rf build", "status": "waiting",
                "options": [{"decision": "accept", "label": "Approve"}]})),
            event(7, "runtime-request.updated", json!({"id": "req-10", "status": "pending"})),
            event(8, "turn-item.updated", json!({"id": "ap2", "runId": "r2", "type": "approval_request",
                "requestId": "req-10", "requestKind": "command", "prompt": "rm -rf build", "status": "waiting",
                "options": [{"decision": "accept", "label": "Approve"}]})),
        ],
    );
    let seen = until_sequence(&fake, &mut events, 9).await;
    let opened = seen
        .iter()
        .filter(|event| matches!(event, AgentEvent::RequestOpened { .. }))
        .count();
    assert_eq!(opened, 1);
    assert!(seen.contains(&AgentEvent::ItemUpdated {
        item: ItemId(1),
        detail: ItemDetail::Request {
            request: RequestId("req-10".to_owned()),
        },
    }));
    assert!(seen.contains(&AgentEvent::RequestOpened {
        request: PendingRequest {
            id: RequestId("req-10".to_owned()),
            turn: TurnId(2),
            request: Request::Approval {
                kind: "command".to_owned(),
                prompt: "rm -rf build".to_owned(),
                reason: None,
                options: vec![ApprovalOption {
                    decision: "accept".to_owned(),
                    label: "Approve".to_owned(),
                    warning: None,
                }],
            },
        },
    }));
}

#[tokio::test]
async fn a_cancelled_or_interrupted_item_is_finished_live_and_in_the_snapshot() {
    let (fake, thread) = follow(
        projection(json!({
            "runs": [run("r2", 2, "running", "m2")],
            "turnItems": [{"id": "c1", "runId": "r2", "type": "command_execution", "status": "interrupted",
                "input": "npm test", "startedAt": "2026-11-15T10:02:00.000Z", "completedAt": "2026-11-15T10:02:01.000Z"}],
        })),
        5,
    )
    .await;
    assert_eq!(
        thread.snapshot().transcript[0].status,
        Some(ItemStatus::Stopped)
    );
    let (_, mut events) = thread.subscribe();
    fake.push(
        SUBSCRIBE,
        vec![event(
            6,
            "turn-item.updated",
            json!({"id": "c2", "runId": "r2", "type": "command_execution",
            "status": "cancelled", "input": "npm test"}),
        )],
    );
    let seen = until_sequence(&fake, &mut events, 7).await;
    assert_eq!(
        seen,
        vec![
            AgentEvent::ItemStarted {
                turn: TurnId(2),
                item: ItemId(2),
                kind: ItemKind::CommandExecution,
                detail: ItemDetail::Tool {
                    name: "bash".to_owned(),
                    target: "npm test".to_owned()
                },
            },
            AgentEvent::ItemCompleted {
                turn: TurnId(2),
                item: ItemId(2),
                kind: ItemKind::CommandExecution,
                text: String::new(),
                status: ItemStatus::Stopped,
                duration_ms: None,
            },
        ]
    );
}

#[tokio::test]
async fn an_approval_request_takes_its_place_in_the_transcript_while_pending() {
    let (_fake, thread) = follow(
        projection(json!({
            "runs": [run("r2", 2, "running", "m2")],
            "runtimeRequests": [{"id": "req-5", "status": "pending"}],
            "turnItems": [
                {"id": "a1", "runId": "r2", "type": "assistant_message", "status": "completed", "text": "First"},
                {"id": "ap1", "runId": "r2", "type": "approval_request", "requestId": "req-5", "requestKind": "command",
                    "prompt": "rm -rf build", "status": "waiting", "options": []},
                {"id": "a2", "runId": "r2", "type": "assistant_message", "status": "completed", "text": "Last"},
            ],
        })),
        5,
    )
    .await;
    let places: Vec<(ItemKind, ItemDetail)> = thread
        .snapshot()
        .transcript
        .into_iter()
        .map(|item| (item.kind, item.detail))
        .collect();
    assert_eq!(
        places,
        vec![
            (ItemKind::AssistantMessage, ItemDetail::None),
            (
                ItemKind::ApprovalRequest,
                ItemDetail::Request {
                    request: RequestId("req-5".to_owned())
                }
            ),
            (ItemKind::AssistantMessage, ItemDetail::None),
        ]
    );
}

#[tokio::test]
async fn an_assistant_message_names_the_message_t3_cites_it_by() {
    let (_fake, thread) = follow(
        projection(json!({
            "runs": [run("r2", 2, "running", "m2")],
            "turnItems": [
                {"id": "a1", "runId": "r2", "type": "assistant_message", "status": "completed",
                    "messageId": "msg-42", "text": "Hi"},
            ],
        })),
        5,
    )
    .await;
    assert_eq!(
        thread.snapshot().transcript[0].detail,
        ItemDetail::Message {
            message_id: "msg-42".to_owned()
        }
    );
}

#[tokio::test]
async fn a_steer_says_whether_the_agent_has_read_it() {
    let (fake, thread) = follow(
        projection(json!({
            "runs": [run("r2", 2, "running", "m2")],
            "turnItems": [{"id": "s1", "runId": "r2", "type": "user_message", "status": "pending",
                "inputIntent": "steer", "text": "You okay?"}],
        })),
        5,
    )
    .await;
    let steer = ItemDetail::Steer {
        waiting: true,
        promoted: false,
    };
    assert_eq!(thread.snapshot().transcript[0].detail, steer);
    let (_, mut events) = thread.subscribe();
    fake.push(
        SUBSCRIBE,
        vec![event(
            6,
            "turn-item.updated",
            json!({"id": "s1", "runId": "r2", "type": "user_message",
            "status": "completed", "inputIntent": "steer", "text": "You okay?"}),
        )],
    );
    let seen = until_sequence(&fake, &mut events, 7).await;
    assert_eq!(
        seen,
        vec![
            AgentEvent::ItemUpdated {
                item: ItemId(1),
                detail: ItemDetail::Steer {
                    waiting: false,
                    promoted: false,
                },
            },
            AgentEvent::ItemCompleted {
                turn: TurnId(2),
                item: ItemId(1),
                kind: ItemKind::UserMessage,
                text: "You okay?".to_owned(),
                status: ItemStatus::Completed,
                duration_ms: None,
            },
        ]
    );
}

#[tokio::test]
async fn a_system_notice_is_a_timeline_entry_that_warns_when_its_level_is_not_info() {
    let (fake, thread) = follow(
        projection(json!({
            "runs": [run("r2", 2, "running", "m2")],
            "turnItems": [{"id": "n1", "runId": "r2", "type": "system_notice", "status": "completed",
                "level": "warning", "message": "Rate limit reached"}],
        })),
        5,
    )
    .await;
    let transcript = thread.snapshot().transcript;
    assert_eq!(transcript[0].kind, ItemKind::SystemNotice);
    assert_eq!(transcript[0].detail, ItemDetail::Notice { warning: true });
    assert_eq!(transcript[0].text, "Rate limit reached");
    let (_, mut events) = thread.subscribe();
    fake.push(
        SUBSCRIBE,
        vec![event(
            6,
            "turn-item.updated",
            json!({"id": "n2", "runId": "r2", "type": "system_notice",
            "status": "completed", "level": "info", "message": "Resumed"}),
        )],
    );
    let seen = until_sequence(&fake, &mut events, 7).await;
    assert_eq!(
        seen,
        vec![
            AgentEvent::ItemStarted {
                turn: TurnId(2),
                item: ItemId(2),
                kind: ItemKind::SystemNotice,
                detail: ItemDetail::Notice { warning: false },
            },
            AgentEvent::ContentDelta {
                item: ItemId(2),
                delta: "Resumed".to_owned(),
            },
            AgentEvent::ItemCompleted {
                turn: TurnId(2),
                item: ItemId(2),
                kind: ItemKind::SystemNotice,
                text: "Resumed".to_owned(),
                status: ItemStatus::Completed,
                duration_ms: None,
            },
        ]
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
                 ]},
            ],
        })),
        1,
    )
    .await;
    thread.send("later", false).await.unwrap();
    assert_eq!(
        command(&fake),
        json!({"type": "message.dispatch", "threadId": "thread-1", "text": "later",
            "attachments": [], "createdBy": "user", "creationSource": "web",
            "dispatchMode": {"type": "queue_after_active"}})
    );
    thread.send("now", true).await.unwrap();
    let sent = command(&fake);
    assert_eq!(sent["dispatchMode"], json!({"type": "start_immediately"}));
    assert_eq!(sent["deliveryIntent"], "steer");
    thread.stop().await.unwrap();
    assert_eq!(
        command(&fake),
        json!({"type": "thread.stop", "threadId": "thread-1"})
    );

    thread
        .respond(&RequestId("req-1".to_owned()), "accept")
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
                ("tags".to_owned(), vec!["a".to_owned(), "b".to_owned()]),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        command(&fake)["answers"],
        json!({"scope": "docs", "tags": ["a", "b"]})
    );
    thread
        .dismiss(&RequestId("req-2".to_owned()))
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
    thread.send("go", false).await.unwrap();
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
async fn a_browser_tab_list_t3_fails_to_send_after_a_change_is_fetched_again() {
    let lists = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = lists.clone();
    let (fake, thread) = follow_answering(projection(json!({})), 1, move |tag, _, id| match tag {
        "preview.list" => match counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
            0 => vec![ok(id, json!({"sessions": [{"tabId": "tab-1", "runtime": "server", "navStatus": {"_tag": "Idle"}}]}))],
            1 => vec![fail(id, json!("busy"))],
            _ => vec![ok(id, json!({"sessions": []}))],
        },
        "subscribePreviewEvents" => Vec::new(),
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let mut tabs = thread.browser_tabs().await.unwrap();
    assert_eq!(tabs.current().len(), 1);

    fake.push(
        "subscribePreviewEvents",
        vec![json!({"threadId": "thread-1"})],
    );

    let closed = within("the list after T3 failed once", tabs.changed()).await;
    assert_eq!(closed, Some(Vec::new()));
}
