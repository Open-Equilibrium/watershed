use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, fail, ok};
use super::thread::{event, follow, follow_answering, projection, run, until_sequence};
use super::until;
use crate::harness::SUBSCRIBE;
use crate::thread::Thread;
use crate::{CompactFirst, Outgoing, ThreadActivity};

const COMMAND: &str = "orchestration.dispatchCommand";
const SUGGESTION: &str = "orchestration.subscribePromptSuggestion";
const SETUP: &str = "subscribeWorktreeSetup";
const CONFIG: &str = "server.getConfig";
const STARTED: &str = "2026-11-15T10:00:00.000Z";
const ENDED: &str = "2026-11-15T10:01:00.000Z";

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
    thread.send_with("Go on", false, &compact()).await.unwrap();
    assert_eq!(sent(&fake)[1..], [queued("Go on")]);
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
async fn the_compaction_offer_follows_the_cache_lifetime_live_work_and_the_persons_answer() {
    let records = large(|records| {
        let rolled_back = ended("r2", 3, "rolled_back");
        records["runs"].as_array_mut().unwrap().push(rolled_back);
        let compacted = json!({"id": "c", "runId": "r2", "type": "compaction",
            "status": "completed", "completedAt": "2026-11-15T10:02:00.000Z",
            "afterTokenCount": 1_000});
        records["turnItems"].as_array_mut().unwrap().push(compacted);
    });
    let failed = AtomicBool::new(false);
    let (fake, thread) = follow_answering(records, 0, move |tag, _, id| {
        if tag != CONFIG {
            return vec![ok(id, json!({}))];
        }
        if failed.swap(true, Ordering::SeqCst) {
            return vec![ok(id, config("claudeAgent", "onReturn"))];
        }
        vec![fail(
            id,
            json!([{"_tag": "Fail", "error": {"message": "busy"}}]),
        )]
    })
    .await;
    shows(&thread, "the compaction", offers).await;
    let from_ms = crate::t3::millis(&json!(ENDED)).unwrap() + 300_000;
    assert_eq!(
        thread.snapshot().activity.compact_first,
        Some(CompactFirst {
            tokens: 210_000,
            from_ms
        })
    );
    let question =
        "This session is 2h 10m old and uses 210,000 tokens. Compact it before continuing?";
    let never = json!({"id": "q", "status": "resolved", "kind": "user_input",
        "answers": {question: "Don't ask again"}});
    fake.push(SUBSCRIBE, vec![event(1, "runtime-request.updated", never)]);
    shows(&thread, "no compaction", |activity| !offers(activity)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_withdrawn_turn_leaves_the_suggestion_of_the_turn_before() {
    let mut withdrawn = ended("r2", 2, "cancelled");
    withdrawn["startedAt"] = Value::Null;
    let records = projection(json!({"runs": [ended("r1", 1, "completed"), withdrawn]}));
    let (_fake, thread) = follow_answering(records, 0, |tag, _, id| match tag {
        SUGGESTION => vec![chunk(
            id,
            vec![json!({"runId": "r1", "text": "Run the tests"})],
        )],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    shows(&thread, "the suggestion", |activity| {
        activity.suggestion.is_some()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_setup_that_went_well_goes_and_a_failed_one_stays_after_t3_drops_it() {
    let setup = |phase: &str, sequence: u64| json!({"attemptId": "one", "phase": phase, "sequence": sequence, "stages": []});
    let records = projection(json!({"runs": [run("r1", 1, "running", "m")]}));
    let (fake, thread) = follow_answering(records, 0, move |tag, _, id| match tag {
        SETUP => vec![chunk(id, vec![setup("running", 1)])],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    shows(&thread, "the setup", |activity| activity.setup.is_some()).await;
    fake.push(SETUP, vec![setup("done", 2)]);
    shows(&thread, "no finished setup", |activity| {
        activity.setup.is_none()
    })
    .await;
    let (_, mut events) = thread.subscribe();
    fake.push(SETUP, vec![setup("failed", 3), Value::Null]);
    shows(&thread, "the failed setup", |activity| {
        activity.setup.is_some()
    })
    .await;
    until_sequence(&fake, &mut events, 1).await;
    assert!(thread.snapshot().activity.setup.is_some());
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
            .map(|failure| {
                let message = String::from(failure.message);
                (message, failure.detail.is_some(), failure.source)
            })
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
