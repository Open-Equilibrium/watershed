use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, ok};
use crate::host::workflows::{
    answer, cancel, definitions, delete_definition, inbox, resume, run, save_definition,
};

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
        "workflows.get" => vec![ok(
            id,
            json!({"run": run_of("paused"), "questions": [question()],
                "steps": [{"name": "deploy", "kind": "queue", "status": "running",
                    "attempts": 2, "detail": "Waiting", "ahead": 2}]}),
        )],
        _ => vec![ok(id, Value::Null)],
    })
    .await;
    let client = fake.client().await;
    let listed = inbox(&client).await.unwrap();
    assert_eq!(listed.runs[0].status, "waiting");
    let asked = &listed.questions[0];
    assert_eq!((asked.title.as_str(), asked.choices.len()), ("Ship it?", 2));
    assert!(asked.choices[1].require_reason);
    let shown = run(&client, "run-1").await.unwrap();
    assert_eq!(
        shown.resumes_at.as_deref(),
        Some("2026-12-06T10:00:00.000Z")
    );
    assert_eq!(
        (shown.steps[0].attempts, shown.steps[0].ahead),
        (2, Some(2))
    );
    answer(&client, "run-1", "approve", "no", Some(" Not ready "))
        .await
        .unwrap();
    resume(&client, "run-1").await.unwrap();
    cancel(&client, "run-1").await.unwrap();
    assert_eq!(
        fake.payloads("workflows.answer"),
        [json!({"runId": "run-1", "name": "approve", "choice": "no", "reason": "Not ready"})]
    );
    assert_eq!(
        fake.payloads("workflows.cancel"),
        [json!({"runId": "run-1"})]
    );
    let empty = Fake::start(|_, _, id| vec![ok(id, Value::Null)]).await;
    assert!(inbox(&empty.client().await).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn definitions_are_read_saved_and_deleted_with_t3s_problems() {
    let fake = Fake::start(|tag, _, id| match tag {
        "workflows.getDefinition" => vec![ok(
            id,
            json!({"directory": "/w", "single": false, "problems": [],
                "files": [{"name": "release.ts", "source": "1", "workflows": ["release@1"],
                    "problems": [{"message": "Unexpected token", "line": 3}]}]}),
        )],
        _ => vec![ok(
            id,
            json!({"changed": true, "problems": [{"message": "Broken"}]}),
        )],
    })
    .await;
    let client = fake.client().await;
    let read = definitions(&client).await.unwrap();
    assert_eq!(read.files[0].workflows, ["release@1"]);
    assert_eq!(read.files[0].problems[0].line, Some(3));
    let saved = save_definition(&client, "release.ts", "2").await.unwrap();
    assert!(saved.changed);
    assert_eq!(saved.problems[0].message, "Broken");
    delete_definition(&client, "release.ts").await.unwrap();
    assert_eq!(
        fake.payloads("workflows.saveDefinition"),
        [json!({"name": "release.ts", "source": "2"})]
    );
    assert_eq!(
        fake.payloads("workflows.deleteDefinition"),
        [json!({"name": "release.ts"})]
    );
}
