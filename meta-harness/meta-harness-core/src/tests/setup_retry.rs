use serde_json::{Value, json};

use super::fake_t3::ok;
use super::thread::{SUBSCRIBE, event, follow_answering, projection, run, until_sequence};
use crate::event::{AgentEvent, ItemKind};

const COMMAND: &str = "orchestration.dispatchCommand";

fn stopped(id: &str, ordinal: u64, status: &str, preparation: &str) -> Value {
    let mut run = run(id, ordinal, status, "m");
    run["startedAt"] = Value::Null;
    run["workspacePreparation"] = json!({"type": preparation});
    run
}

fn preparation(run: &str, status: &str) -> Value {
    json!({"id": format!("prepare-{run}"), "runId": run, "type": "command_execution",
        "input": "Preparing workspace", "status": status})
}

fn failure(run: &str, status: &str, code: &str) -> Value {
    json!({"id": format!("error-{run}"), "runId": run, "type": "error", "status": status,
        "failure": {"code": code, "message": "git failed"}})
}

fn failed(run: &str) -> Value {
    failure(run, "failed", "workspace_preparation_failed")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_setup_that_failed_or_was_stopped_can_run_again_and_its_failure_then_leaves_the_chat() {
    let mut began = stopped("r5", 5, "interrupted", "worktree");
    began["startedAt"] = json!("2026-11-15T10:00:00.000Z");
    let (fake, thread) = follow_answering(
        projection(json!({
            "runs": [
                stopped("r1", 1, "failed", "worktree"),
                stopped("r2", 2, "failed", "worktree"),
                stopped("r3", 3, "interrupted", "worktree"),
                stopped("r4", 4, "interrupted", "root"),
                began,
                run("r6", 6, "failed", "m"),
            ],
            "turnItems": [
                failed("r1"),
                failure("r2", "failed", "provider_error"),
                preparation("r3", "interrupted"),
                preparation("r4", "interrupted"),
                preparation("r5", "interrupted"),
                failed("r6"),
            ],
        })),
        0,
        |_, _, id| vec![ok(id, json!({}))],
    )
    .await;
    let retryable = || -> Vec<u64> {
        let turns = thread.snapshot().turns;
        turns
            .iter()
            .filter(|t| t.retryable)
            .map(|t| t.number)
            .collect()
    };
    assert_eq!(retryable(), [1, 3]);

    let refused = thread.retry_setup(2).await.unwrap_err();
    assert_eq!(refused, "Turn 2 has no setup to retry.");
    thread.retry_setup(1).await.unwrap();
    let sent = fake.payloads(COMMAND);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["type"], "prepared-run.retry");
    assert_eq!(sent[0]["runId"], "r1");
    assert_eq!(sent[0]["threadId"], "thread-1");

    let (_, mut events) = thread.subscribe();
    fake.push(
        SUBSCRIBE,
        vec![
            event(1, "run.updated", stopped("r1", 1, "preparing", "worktree")),
            event(
                2,
                "turn-item.updated",
                failure("r1", "cancelled", "workspace_preparation_failed"),
            ),
        ],
    );
    let told = until_sequence(&fake, &mut events, 3).await;
    assert!(told.contains(&AgentEvent::RolledBack), "{told:?}");
    assert_eq!(retryable(), [3]);
    let errors = |thread: &crate::Thread| {
        let shown = thread.snapshot().transcript;
        shown
            .iter()
            .filter(|item| item.kind == ItemKind::Error)
            .count()
    };
    assert_eq!(errors(&thread), 2);

    fake.push(
        SUBSCRIBE,
        vec![
            event(4, "run.updated", stopped("r1", 1, "failed", "worktree")),
            event(5, "turn-item.updated", failed("r1")),
        ],
    );
    let told = until_sequence(&fake, &mut events, 6).await;
    let told = told.iter().rev().find_map(|event| match event {
        AgentEvent::TurnsChanged { turns, .. } => turns.first(),
        _ => None,
    });
    assert_eq!(
        told.map(|turn| (turn.number, turn.retryable)),
        Some((1, true))
    );
    assert_eq!(retryable(), [1, 3]);
    assert_eq!(errors(&thread), 3);
}
