use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, ok};
use super::thread::{SUBSCRIBE, event, follow, follow_answering, projection, run};
use super::until;
use crate::thread::Thread;
use crate::{
    CompactFirst, Outgoing, PromptSuggestion, SetupPhase, SetupStageKind, SetupStatus,
    ThreadActivity,
};

const COMMAND: &str = "orchestration.dispatchCommand";
const SUGGESTION: &str = "orchestration.subscribePromptSuggestion";
const SETUP: &str = "subscribeWorktreeSetup";
const CONFIG: &str = "server.getConfig";
const STARTED: &str = "2026-11-15T10:00:00.000Z";
const ENDED: &str = "2026-11-15T10:01:00.000Z";
const ENDED_MS: u64 = 1_794_736_860_000;

fn ended(id: &str, ordinal: u64, status: &str) -> Value {
    let mut run = run(id, ordinal, status, "m");
    run["completedAt"] = json!(ENDED);
    run["rootNodeId"] = json!("root");
    run
}

async fn shows(thread: &Thread, what: &str, is: impl Fn(&ThreadActivity) -> bool) {
    until(what.to_owned(), || is(&thread.snapshot().activity)).await;
}

fn sent(fake: &Fake) -> Vec<Value> {
    fake.payloads(COMMAND)
        .into_iter()
        .map(|mut command| {
            let fields = command.as_object_mut().unwrap();
            fields.retain(|key, _| {
                [
                    "text",
                    "dispatchMode",
                    "deliveryIntent",
                    "freshContext",
                    "idleCompaction",
                ]
                .contains(&key.as_str())
            });
            command
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fresh_session_waits_for_a_running_turn_and_never_steers_or_compacts() {
    let fresh = || Outgoing {
        fresh: true,
        compact: true,
        ..Outgoing::default()
    };
    let (fake, thread) = follow(projection(json!({})), 0).await;
    thread.send_with("Start over", true, fresh()).await.unwrap();
    assert_eq!(
        sent(&fake),
        [
            json!({"text": "Start over", "dispatchMode": {"type": "start_immediately"},
            "deliveryIntent": "auto", "freshContext": true})
        ]
    );
    let running = projection(json!({"runs": [run("r", 1, "running", "m")]}));
    let (fake, thread) = follow(running, 0).await;
    thread.send_with("Start over", true, fresh()).await.unwrap();
    assert_eq!(
        sent(&fake),
        [
            json!({"text": "Start over", "dispatchMode": {"type": "queue_after_active"},
            "freshContext": true})
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn compact_and_send_compacts_the_history_and_queues_the_message_behind_it() {
    let (fake, thread) = follow(projection(json!({})), 0).await;
    let compact = || Outgoing {
        compact: true,
        ..Outgoing::default()
    };
    thread.send_with("Go on", false, compact()).await.unwrap();
    thread
        .send_with("/Compact keep the plan", false, compact())
        .await
        .unwrap();
    assert_eq!(
        sent(&fake),
        [
            json!({"text": "/compact", "dispatchMode": {"type": "start_immediately"},
                "deliveryIntent": "auto", "idleCompaction": "onReturn"}),
            json!({"text": "Go on", "dispatchMode": {"type": "queue_after_active"}}),
            json!({"text": "/Compact keep the plan",
                "dispatchMode": {"type": "start_immediately"}, "deliveryIntent": "auto"}),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_message_that_started_a_fresh_session_says_so() {
    let (_fake, thread) = follow(
        projection(json!({"turnItems": [
            {"id": "a", "type": "user_message", "status": "completed", "text": "One"},
            {"id": "b", "type": "user_message", "status": "completed", "text": "Two", "freshContext": true},
        ]})),
        0,
    )
    .await;
    let fresh: Vec<bool> = thread
        .snapshot()
        .transcript
        .iter()
        .map(|item| item.attached.fresh_session)
        .collect();
    assert_eq!(fresh, [false, true]);
}

fn large(patch: impl Fn(&mut Value)) -> Value {
    let mut records = projection(json!({
        "runs": [ended("r", 1, "completed")],
        "providerThreads": [{"id": "p", "providerInstanceId": "claude"}],
        "providerTurns": [
            {"id": "old", "providerThreadId": "p", "tokenUsage": {"usedTokens": 900_000, "updatedAt": STARTED}},
            {"id": "new", "providerThreadId": "p", "tokenUsage":
                {"usedTokens": 210_000, "updatedAt": ENDED, "promptCacheTtlMs": 300_000}},
        ],
        "turnItems": [{"id": "u", "runId": "r", "type": "user_message", "status": "completed", "text": "Go"}],
    }));
    records["thread"]["activeProviderThreadId"] = json!("p");
    records["thread"]["modelSelection"] = json!({"instanceId": "claude", "model": "opus"});
    patch(&mut records);
    records
}

fn config(driver: &str, mode: &str) -> Value {
    json!({
        "settings": {"compactIdleThreads": true, "idleCompaction": mode,
            "providerInstances": {"claude": {"config": {"idleCompaction": "default"}}}},
        "providers": [{"instanceId": "claude", "driver": driver, "slashCommands": [{"name": "compact"}]}],
    })
}

async fn compacting(records: Value, config: Value) -> (Fake, Thread) {
    follow_answering(records, 0, move |tag, _, id| {
        vec![ok(
            id,
            if tag == CONFIG {
                config.clone()
            } else {
                json!({})
            },
        )]
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_history_whose_cache_expires_can_be_compacted_first() {
    let (_fake, thread) = compacting(large(|_| {}), config("claudeAgent", "onReturn")).await;
    shows(&thread, "the compaction", |activity| {
        activity.compact_first
            == Some(CompactFirst {
                tokens: 210_000,
                from_ms: ENDED_MS + 300_000,
            })
    })
    .await;

    let refused = [
        (large(|_| {}), config("claudeAgent", "off")),
        (large(|_| {}), config("codex", "onReturn")),
    ];
    for (records, config) in refused {
        let (fake, thread) = compacting(records, config).await;
        fake.received(CONFIG, 1).await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(thread.snapshot().activity.compact_first, None);
    }
}

type Change = Box<dyn Fn(&mut Value)>;

#[tokio::test(flavor = "multi_thread")]
async fn a_history_that_is_small_busy_or_kept_on_purpose_is_never_compacted_first() {
    let question =
        "This session is 2h 10m old and uses 210,000 tokens. Compact it before continuing?";
    let cases: [(&str, Change); 7] = [
        (
            "compacted since",
            Box::new(|records| {
                records["turnItems"].as_array_mut().unwrap().push(
                    json!({"id": "c", "type": "compaction", "status": "completed",
                        "afterTokenCount": 20_000, "completedAt": "2026-11-15T10:02:00.000Z"}),
                );
            }),
        ),
        (
            "rewound",
            Box::new(|records| {
                records["runs"] =
                    json!([ended("r0", 1, "completed"), ended("r", 2, "rolled_back")]);
                records["attempts"] = json!([{"id": "a", "runId": "r"}]);
                for turn in records["providerTurns"].as_array_mut().unwrap() {
                    turn["runAttemptId"] = json!("a");
                }
            }),
        ),
        (
            "running",
            Box::new(|records| records["runs"] = json!([run("r", 1, "running", "m")])),
        ),
        (
            "asking",
            Box::new(|records| {
                records["runtimeRequests"] = json!([{"id": "q", "status": "pending"}]);
            }),
        ),
        (
            "only compacted",
            Box::new(|records| records["turnItems"][0]["text"] = json!("/compact")),
        ),
        (
            "answered with never",
            Box::new(move |records| {
                records["runtimeRequests"] = json!([{"id": "q", "status": "resolved",
                    "kind": "user_input", "answers": {question: "Don't ask again"}}]);
            }),
        ),
        (
            "handed to another provider",
            Box::new(|records| records["thread"]["modelSelection"]["instanceId"] = json!("codex")),
        ),
    ];
    for (what, patch) in cases {
        let (fake, thread) = compacting(large(patch), config("claudeAgent", "onReturn")).await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(thread.snapshot().activity.compact_first, None, "{what}");
        assert!(fake.payloads(CONFIG).is_empty(), "{what}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_next_prompt_is_suggested_only_while_its_turn_is_the_latest_completed_one() {
    let (fake, thread) = follow_answering(
        projection(json!({"runs": [ended("r1", 1, "completed")]})),
        0,
        |tag, _, id| match tag {
            SUGGESTION => vec![chunk(
                id,
                vec![Value::Null, json!({"runId": "r1", "text": "Run the tests"})],
            )],
            _ => vec![ok(id, json!({}))],
        },
    )
    .await;
    let suggested = PromptSuggestion {
        run: "r1".to_owned(),
        text: "Run the tests".to_owned(),
    };
    shows(&thread, "the suggestion", |activity| {
        activity.suggestion.as_ref() == Some(&suggested)
    })
    .await;
    let (before, mut events) = thread.subscribe();
    fake.push(SUGGESTION, vec![Value::Null]);
    let told = events.recv().await.unwrap();
    let crate::AgentEvent::ActivityChanged { activity } = told.event else {
        panic!("{told:?}");
    };
    assert_eq!(activity.suggestion, None);
    assert!(activity.revision > before.activity.revision);

    fake.push(SUGGESTION, vec![json!({"runId": "r1", "text": "Again"})]);
    shows(&thread, "the next suggestion", |activity| {
        activity.suggestion.is_some()
    })
    .await;
    let mut withdrawn = ended("r2", 2, "cancelled");
    withdrawn["startedAt"] = Value::Null;
    fake.push(SUBSCRIBE, vec![event(1, "run.created", withdrawn)]);
    until("the withdrawn turn".to_owned(), || {
        thread.snapshot().sequence == 1
    })
    .await;
    assert!(thread.snapshot().activity.suggestion.is_some());
    fake.push(
        SUBSCRIBE,
        vec![event(2, "run.created", run("r3", 3, "running", "m3"))],
    );
    shows(&thread, "no suggestion", |activity| {
        activity.suggestion.is_none()
    })
    .await;
}

fn setup(phase: &str, sequence: u64, agent: &str) -> Value {
    json!({
        "threadId": "thread-1", "phase": phase, "startedAt": STARTED,
        "endedAt": if phase == "running" { Value::Null } else { json!(ENDED) },
        "branch": "t3/a", "baseRef": "main", "worktreePath": "/trees/a",
        "setupScript": {"name": "Install", "command": "npm ci", "terminalId": "setup-1"},
        "stages": [
            {"id": "checkout", "status": "running", "startedAt": STARTED, "endedAt": null,
                "percent": 40, "detail": "4 of 10", "tail": ["a", "b"]},
            {"id": "later-t3", "status": "running", "startedAt": null, "endedAt": null,
                "percent": null, "detail": null, "tail": []},
            {"id": "setup-script", "status": if phase == "done" { "failed" } else { "pending" },
                "startedAt": null, "endedAt": null, "percent": null, "detail": null, "tail": []},
            {"id": "agent", "status": agent, "startedAt": null, "endedAt": null,
                "percent": null, "detail": null, "tail": []},
        ],
        "error": null, "sequence": sequence, "attemptId": "one",
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_setup_shows_its_progress_and_stays_after_t3_drops_it() {
    let (fake, thread) = follow_answering(
        projection(json!({"runs": [run("r1", 1, "preparing", "m")]})),
        0,
        |tag, _, id| match tag {
            SETUP => vec![chunk(id, vec![setup("running", 4, "pending")])],
            "worktreeSetup.cancel" => vec![ok(id, json!({"cancelled": true}))],
            _ => vec![ok(id, json!({}))],
        },
    )
    .await;
    shows(&thread, "the setup", |activity| activity.setup.is_some()).await;
    let shown = thread.snapshot().activity.setup.unwrap();
    assert_eq!(shown.phase, SetupPhase::Running);
    assert_eq!(shown.branch.as_deref(), Some("t3/a"));
    assert_eq!(shown.script.as_ref().unwrap().terminal, "setup-1");
    assert!(!shown.handed_off);
    let stages: Vec<_> = shown
        .stages
        .iter()
        .map(|stage| (stage.kind, stage.status, stage.percent, stage.tail.len()))
        .collect();
    assert_eq!(
        stages,
        [
            (SetupStageKind::Checkout, SetupStatus::Running, Some(40), 2),
            (SetupStageKind::Script, SetupStatus::Pending, None, 0),
            (SetupStageKind::Agent, SetupStatus::Pending, None, 0),
        ]
    );
    assert_eq!(
        fake.payloads(SETUP),
        [json!({"threadId": "thread-1", "includeProjectCheck": true})]
    );
    assert!(thread.cancel_setup().await.unwrap());

    fake.push(
        SETUP,
        vec![setup("running", 3, "done"), setup("running", 5, "done")],
    );
    fake.push(
        SUBSCRIBE,
        vec![event(1, "run.updated", run("r1", 1, "running", "m"))],
    );
    shows(&thread, "the handoff to the agent", |activity| {
        activity
            .setup
            .as_ref()
            .is_some_and(|setup| setup.handed_off)
    })
    .await;
    fake.push(SETUP, vec![setup("done", 6, "done"), Value::Null]);
    shows(&thread, "the failed script", |activity| {
        activity
            .setup
            .as_ref()
            .is_some_and(|setup| setup.phase == SetupPhase::Done)
    })
    .await;
    let message =
        |id: &str, at: &str| json!({"id": id, "role": "user", "text": "x", "createdAt": at});
    fake.push(
        SUBSCRIBE,
        vec![
            event(2, "message.updated", message("m", STARTED)),
            event(
                3,
                "message.updated",
                message("m2", "2026-11-15T10:00:30.000Z"),
            ),
        ],
    );
    until("the messages".to_owned(), || {
        thread.snapshot().sequence == 3
    })
    .await;
    assert!(thread.snapshot().activity.setup.is_some());
    fake.push(
        SUBSCRIBE,
        vec![event(
            4,
            "message.updated",
            message("m3", "2026-11-15T10:02:00.000Z"),
        )],
    );
    shows(&thread, "no setup after a follow-up", |activity| {
        activity.setup.is_none()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_setup_that_went_well_or_was_dropped_while_running_is_not_kept() {
    let mut fine = setup("done", 2, "done");
    fine["stages"][2]["status"] = json!("done");
    let mut other = setup("running", 1, "pending");
    other["attemptId"] = json!("two");
    let (fake, thread) = follow_answering(
        projection(json!({"runs": [run("r1", 1, "running", "m")]})),
        0,
        move |tag, _, id| match tag {
            SETUP => vec![chunk(id, vec![setup("running", 1, "done")])],
            _ => vec![ok(id, json!({}))],
        },
    )
    .await;
    shows(&thread, "the setup", |activity| activity.setup.is_some()).await;
    fake.push(SETUP, vec![fine]);
    shows(&thread, "no finished setup", |activity| {
        activity.setup.is_none()
    })
    .await;
    fake.push(SETUP, vec![other]);
    shows(&thread, "the next attempt", |activity| {
        activity.setup.is_some()
    })
    .await;
    fake.push(SETUP, vec![Value::Null]);
    shows(&thread, "no dropped setup", |activity| {
        activity.setup.is_none()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_tells_the_error_its_session_or_its_latest_turn_ended_with() {
    let failure = json!({"id": "e", "runId": "r1", "nodeId": "root", "type": "error", "status": "failed",
        "updatedAt": ENDED, "completedAt": ENDED,
        "failure": {"class": "provider", "message": "{\"error\":{\"message\":\"No credit\"}}"}});
    let session =
        |error: Value| json!([{"id": "s", "providerInstanceId": "claude", "lastError": error}]);
    let records = |runs: Value, sessions: Value| {
        let mut records = projection(json!({
            "runs": runs, "turnItems": [failure.clone()], "providerSessions": sessions,
        }));
        records["thread"]["providerInstanceId"] = json!("claude");
        records
    };
    let told = async |records: Value| {
        let (_fake, thread) = follow(records, 0).await;
        thread
            .snapshot()
            .activity
            .failure
            .map(|failure| (failure.message, failure.detail.is_some(), failure.source))
    };
    let failed = || json!([ended("r1", 1, "failed")]);
    let from_turn = format!("e@{ENDED}");
    assert_eq!(
        told(records(failed(), session(Value::Null))).await,
        Some(("No credit".to_owned(), true, from_turn))
    );
    assert_eq!(
        told(records(failed(), session(json!("Session lost")))).await,
        Some(("Session lost".to_owned(), false, format!("r1@{ENDED}")))
    );
    let again = json!([ended("r1", 1, "failed"), run("r2", 2, "running", "m2")]);
    assert_eq!(told(records(again, session(Value::Null))).await, None);
    let mut limited = records(failed(), session(Value::Null));
    limited["turnItems"][0]["failure"]["class"] = json!("usage_limit");
    assert_eq!(told(limited).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_server_sign_in_reads_as_t3_says_it_without_the_right_to_sign_in() {
    let (_fake, thread) = follow(
        projection(json!({"turnItems": [
            {"id": "n", "type": "system_notice", "status": "completed", "level": "info",
                "message": "Sign in to Linear to finish setting it up.",
                "mcpSignIn": {"server": "Linear", "requested": true}},
        ]})),
        0,
    )
    .await;
    assert_eq!(
        thread.snapshot().transcript[0].text,
        "Linear needs a sign-in in T3 Code"
    );
}
