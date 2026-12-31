use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, ok};

fn run_of(status: &str) -> Value {
    json!({"runId": "run-1", "workflow": "triage", "title": "Triage", "status": status,
        "detail": null, "retired": false, "resumesAt": "2026-12-06T10:00:00.000Z",
        "startedAt": "2026-12-06T09:00:00.000Z", "updatedAt": "2026-12-06T09:30:00.000Z",
        "endedAt": null})
}

fn question() -> Value {
    json!({"runId": "run-1", "name": "approve", "askedAt": "2026-12-06T09:10:00.000Z",
        "request": {"title": "Ship it?", "choices": [
            {"value": "yes", "description": "Release now", "requireReason": false},
            {"value": "no", "description": null, "requireReason": true}]}})
}

#[tokio::test(flavor = "multi_thread")]
async fn runs_and_questions_are_read_and_answered_on_t3() {
    let fake = Fake::start(|tag, _, id| match tag {
        "workflows.subscribe" => vec![chunk(
            id,
            vec![json!({"runs": [run_of("waiting")], "questions": [question()]})],
        )],
        _ => vec![ok(id, Value::Null)],
    })
    .await;
    let host = fake.host().await;
    let mut watch = host.watch_workflows().await.unwrap();
    let listed = watch.current();
    assert_eq!(listed.runs[0].status, "waiting");
    fake.received("workflows.subscribe", 1).await;
    fake.push(
        "workflows.subscribe",
        vec![json!({"runs": [run_of("completed")], "questions": []})],
    );
    let done = watch.changed().await.unwrap();
    assert_eq!(done.runs[0].status, "completed");
    assert!(done.questions.is_empty());
    let asked = &listed.questions[0];
    assert_eq!((asked.title.as_str(), asked.choices.len()), ("Ship it?", 2));
    assert!(asked.choices[1].require_reason);
    host.answer_workflow("run-1", "approve", "no", Some(" Not ready "))
        .await
        .unwrap();
    assert_eq!(
        fake.payloads("workflows.answer"),
        [json!({"runId": "run-1", "name": "approve", "choice": "no", "reason": "Not ready"})]
    );
    let empty = Fake::start(|_, _, id| vec![ok(id, Value::Null)]).await;
    assert!(empty.host().await.watch_workflows().await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn workflow_problems_keep_their_position_only_when_it_fits() {
    let fake = Fake::start(|_, _, id| {
        vec![ok(
            id,
            json!({"files":[{"workflows":["release@1"],"problems":[
            {"line":3},{"line":4294967296_u64}]}]}),
        )]
    })
    .await;
    let read = fake.host().await.workflow_definitions().await.unwrap();
    let file = &read.files[0];
    assert_eq!(file.workflows, ["release@1"]);
    assert_eq!(file.problems[0].line, Some(3));
    assert_eq!(file.problems[1].line, None);
}
