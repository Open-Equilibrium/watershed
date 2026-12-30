use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, fail, ok};
use super::thread::{SUBSCRIBE, event, follow, follow_answering, projection, run};
use super::{until, within};
use crate::backlog::Receiver;
use crate::thread::Thread;
use crate::{
    AgentEvent, CompactFirst, Outgoing, PromptSuggestion, SetupPhase, SetupStageKind, SetupStatus,
    ThreadActivity, ThreadEvent,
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
    thread
        .send_with("Start over", true, &fresh())
        .await
        .unwrap();
    assert_eq!(
        sent(&fake),
        [
            json!({"text": "Start over", "dispatchMode": {"type": "start_immediately"},
            "deliveryIntent": "auto", "freshContext": true})
        ]
    );
    let running = projection(json!({"runs": [run("r", 1, "running", "m")]}));
    let (fake, thread) = follow(running, 0).await;
    thread
        .send_with("Start over", true, &fresh())
        .await
        .unwrap();
    assert_eq!(
        sent(&fake),
        [
            json!({"text": "Start over", "dispatchMode": {"type": "queue_after_active"},
            "freshContext": true})
        ]
    );
}

fn compact() -> Outgoing {
    Outgoing {
        compact: true,
        ..Outgoing::default()
    }
}

fn queued(text: &str) -> Value {
    json!({"text": text, "dispatchMode": {"type": "queue_after_active"}})
}

fn compaction() -> Value {
    json!({"text": "/compact", "dispatchMode": {"type": "start_immediately"},
        "deliveryIntent": "auto", "idleCompaction": "onReturn"})
}

fn offers(activity: &ThreadActivity) -> bool {
    activity.compact_first.is_some()
}

#[tokio::test(flavor = "multi_thread")]
async fn compact_and_send_compacts_the_history_once_and_queues_the_messages_behind_it() {
    let (fake, thread) = compacting(large(|_| {}), config("claudeAgent", "onReturn")).await;
    shows(&thread, "the compaction", offers).await;
    thread
        .send_with("/Compact keep the plan", false, &compact())
        .await
        .unwrap();
    thread.send_with("Go on", false, &compact()).await.unwrap();
    assert!(!offers(&thread.snapshot().activity));
    thread.send_with("And on", false, &compact()).await.unwrap();
    assert_eq!(
        sent(&fake),
        [
            json!({"text": "/Compact keep the plan",
                "dispatchMode": {"type": "start_immediately"}, "deliveryIntent": "auto"}),
            compaction(),
            queued("Go on"),
            queued("And on"),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_sent_while_a_turn_runs_compacts_nothing() {
    let running = projection(json!({"runs": [run("r", 1, "running", "m")]}));
    let (fake, thread) = follow(running, 0).await;
    thread.send_with("Go on", false, &compact()).await.unwrap();
    assert_eq!(sent(&fake), [queued("Go on")]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_fails_after_its_compaction_is_sent_again_without_a_second_one() {
    for (refused, first) in [("/compact", 1), ("Go on", 2)] {
        let failed = AtomicBool::new(false);
        let (fake, thread) = follow_answering(large(|_| {}), 0, move |tag, payload, id| {
            if tag == CONFIG {
                return vec![ok(id, config("claudeAgent", "onReturn"))];
            }
            if payload["text"] == refused && !failed.swap(true, Ordering::SeqCst) {
                return vec![fail(
                    id,
                    json!([{"_tag": "Fail", "error": {"message": "offline"}}]),
                )];
            }
            vec![ok(id, json!({}))]
        })
        .await;
        shows(&thread, "the compaction", offers).await;
        let error = thread
            .send_with("Go on", false, &compact())
            .await
            .unwrap_err();
        assert_eq!(error.contains("being compacted"), first == 2, "{error}");
        assert_eq!(offers(&thread.snapshot().activity), first == 1);
        thread.send_with("Go on", false, &compact()).await.unwrap();
        let mut expected = vec![compaction(); 2];
        expected.truncate(3 - first);
        expected.extend(vec![queued("Go on"); first]);
        assert_eq!(sent(&fake), expected, "{refused}");
    }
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
        "runs": [ended("r0", 1, "completed"), ended("r", 2, "completed")],
        "attempts": [{"id": "a", "runId": "r"}],
        "providerThreads": [{"id": "p", "providerInstanceId": "claude"}],
        "providerTurns": [
            {"id": "old", "providerThreadId": "p", "runAttemptId": "a",
                "tokenUsage": {"usedTokens": 900_000, "updatedAt": STARTED}},
            used(210_000),
        ],
        "turnItems": [{"id": "u", "runId": "r0", "type": "user_message", "status": "completed", "text": "Go"}],
    }));
    records["thread"]["activeProviderThreadId"] = json!("p");
    records["thread"]["modelSelection"] = json!({"instanceId": "claude", "model": "opus"});
    patch(&mut records);
    records
}

fn used(tokens: u64) -> Value {
    json!({"id": "new", "providerThreadId": "p", "runAttemptId": "a", "tokenUsage":
        {"usedTokens": tokens, "updatedAt": ENDED, "promptCacheTtlMs": 300_000}})
}

fn compacted(run: &str) -> Value {
    json!({"id": "c", "runId": run, "type": "compaction", "status": "completed",
        "afterTokenCount": 20_000, "completedAt": "2026-11-15T10:02:00.000Z"})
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

    for config in [config("claudeAgent", "off"), config("codex", "onReturn")] {
        let (fake, thread) = compacting(large(|_| {}), config).await;
        fake.received(CONFIG, 1).await;
        fake.push(
            SUBSCRIBE,
            vec![event(1, "provider-turn.updated", used(220_000))],
        );
        fake.received(CONFIG, 2).await;
        assert_eq!(thread.snapshot().activity.compact_first, None);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_compaction_that_was_rolled_back_leaves_the_history_large() {
    let (_fake, thread) = compacting(
        large(|records| {
            let rolled_back = ended("r2", 3, "rolled_back");
            records["runs"].as_array_mut().unwrap().push(rolled_back);
            records["turnItems"]
                .as_array_mut()
                .unwrap()
                .push(compacted("r2"));
        }),
        config("claudeAgent", "onReturn"),
    )
    .await;
    shows(&thread, "the compaction", |activity| {
        activity
            .compact_first
            .is_some_and(|first| first.tokens == 210_000)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_history_that_gets_small_busy_or_is_kept_on_purpose_is_not_compacted_first() {
    let question =
        "This session is 2h 10m old and uses 210,000 tokens. Compact it before continuing?";
    let mut elsewhere = large(|_| {})["thread"].take();
    elsewhere["modelSelection"]["instanceId"] = json!("codex");
    let cases = [
        ("small", "provider-turn.updated", used(20_000)),
        ("compacted since", "turn-item.updated", compacted("r")),
        ("rewound", "run.updated", ended("r", 2, "rolled_back")),
        ("running", "run.updated", run("r", 2, "running", "m")),
        (
            "asking",
            "runtime-request.updated",
            json!({"id": "q", "status": "pending"}),
        ),
        (
            "only compacted",
            "turn-item.updated",
            json!({"id": "u", "runId": "r0", "type": "user_message", "status": "completed",
                "text": "/compact"}),
        ),
        (
            "answered with never",
            "runtime-request.updated",
            json!({"id": "q", "status": "resolved", "kind": "user_input",
                "answers": {question: "Don't ask again"}}),
        ),
        ("handed to another provider", "thread.updated", elsewhere),
    ];
    for (what, kind, payload) in cases {
        let (fake, thread) = compacting(large(|_| {}), config("claudeAgent", "onReturn")).await;
        shows(&thread, "the compaction", offers).await;
        let (before, mut events) = thread.subscribe();
        assert!(offers(&before.activity), "{what}");
        fake.push(SUBSCRIBE, vec![event(1, kind, payload)]);
        next_activity(&mut events, what, |activity| !offers(activity)).await;
    }
}

async fn next_activity(
    events: &mut Receiver<ThreadEvent>,
    what: &str,
    is: impl Fn(&ThreadActivity) -> bool,
) -> ThreadActivity {
    within(what, async {
        loop {
            let told = events.recv().await.expect("the thread still follows");
            if let AgentEvent::ActivityChanged { activity } = told.event
                && is(&activity)
            {
                return *activity;
            }
        }
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_recovers_its_notices_after_t3_failed_to_tell_them() {
    let asked = AtomicUsize::new(0);
    let (_fake, thread) = follow_answering(large(|_| {}), 0, move |tag, _, id| {
        let failure = || fail(id, json!([{"_tag": "Fail", "error": {"message": "busy"}}]));
        let tries = asked.load(Ordering::SeqCst);
        match tag {
            CONFIG if tries & 1 == 0 => {
                asked.fetch_or(1, Ordering::SeqCst);
                vec![failure()]
            }
            CONFIG => vec![ok(id, config("claudeAgent", "onReturn"))],
            SUGGESTION if tries & 2 == 0 => {
                asked.fetch_or(2, Ordering::SeqCst);
                vec![failure()]
            }
            SUGGESTION => vec![chunk(
                id,
                vec![json!({"runId": "r", "text": "Run the tests"})],
            )],
            SETUP if tries & 4 == 0 => {
                asked.fetch_or(4, Ordering::SeqCst);
                vec![
                    chunk(id, vec![setup("running", 1, "pending")]),
                    ok(id, Value::Null),
                ]
            }
            SETUP => vec![chunk(id, vec![Value::Null])],
            _ => vec![ok(id, json!({}))],
        }
    })
    .await;
    shows(&thread, "the running setup", |activity| {
        activity.setup.is_some()
    })
    .await;
    shows(&thread, "every notice", |activity| {
        offers(activity) && activity.suggestion.is_some() && activity.setup.is_none()
    })
    .await;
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
    let withdrawn = within("the withdrawn suggestion", events.recv())
        .await
        .unwrap();
    assert!(
        matches!(withdrawn.event, AgentEvent::ActivityChanged { activity } if activity.suggestion.is_none())
    );
    assert!(withdrawn.sequence > before.sequence);

    fake.push(SUGGESTION, vec![json!({"runId": "r1", "text": "Again"})]);
    shows(&thread, "the next suggestion", |activity| {
        activity.suggestion.is_some()
    })
    .await;
    let mut withdrawn = ended("r2", 2, "cancelled");
    withdrawn["startedAt"] = Value::Null;
    fake.push(SUBSCRIBE, vec![event(1, "run.created", withdrawn)]);
    until("the withdrawn turn".to_owned(), || thread.applied() == 1).await;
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
    until("the messages".to_owned(), || thread.applied() == 3).await;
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
async fn assignment_model_travels_with_immediate_and_queued_messages() {
    for running in [false, true] {
        let runs = if running {
            json!([run("r", 1, "running", "m")])
        } else {
            json!([])
        };
        let (fake, thread) = follow(projection(json!({"runs": runs})), 0).await;
        let mut wire = serde_json::to_value(Outgoing::default()).unwrap();
        wire["model"] = json!({"instance":"claude","model":"opus","options":[["effort","high"]]});
        thread
            .send_with("assign", false, &serde_json::from_value(wire).unwrap())
            .await
            .unwrap();
        thread
            .send_with("ordinary", false, &Outgoing::default())
            .await
            .unwrap();
        let calls = fake.payloads(COMMAND);
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[0]["dispatchMode"]["type"],
            if running {
                "queue_after_active"
            } else {
                "start_immediately"
            }
        );
        assert_eq!(
            calls[0]["modelSelection"],
            json!({"instanceId":"claude","model":"opus","options":[{"id":"effort","value":"high"}]})
        );
        assert!(calls[1].get("modelSelection").is_none());
    }
}
