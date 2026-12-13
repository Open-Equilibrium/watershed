use serde_json::json;

use super::fake_t3::{Fake, ok};
use crate::host::workflows::{
    answer, cancel, definitions, delete_definition, inbox, resume, run, save_definition,
};

fn run_of(id: &str, status: &str, ended: Option<&str>) -> serde_json::Value {
    json!({
        "runId": id, "workflow": "triage", "version": 1, "title": format!("Triage {id}"),
        "status": status, "detail": null, "result": null, "pauses": 0, "retired": false,
        "resumesAt": null, "parentRunId": null, "parentStep": null,
        "startedAt": "2026-12-06T09:00:00.000Z", "updatedAt": "2026-12-06T09:30:00.000Z",
        "endedAt": ended,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_detail_names_its_steps_with_their_kinds_and_states() {
    let detail = json!({
        "run": run_of("run-1", "paused", None),
        "steps": [
            {"name": "fetch", "kind": "step", "status": "completed", "attempts": 1,
             "detail": null, "startedAt": "2026-12-06T09:00:00.000Z", "endedAt": "2026-12-06T09:01:00.000Z"},
            {"name": "review", "kind": "ask", "status": "running", "attempts": 2,
             "detail": "Waiting for an answer", "startedAt": "2026-12-06T09:01:00.000Z", "endedAt": null},
        ],
        "references": [],
    });
    let fake = Fake::start(move |tag, payload, id| match tag {
        "workflows.get" => {
            assert_eq!(payload["runId"], "run-1");
            vec![ok(id, detail.clone())]
        }
        other => panic!("the run page asked T3 for {other}"),
    })
    .await;
    let client =
        crate::t3::Client::connect(&fake.origin, || Box::pin(async { Ok("token".to_owned()) }))
            .await
            .unwrap();
    let shown = run(&client, "run-1").await.unwrap();
    assert_eq!(shown.run.status, "paused");
    assert_eq!(shown.steps.len(), 2);
    assert_eq!(shown.steps[1].name, "review");
    assert_eq!(shown.steps[1].kind, "ask");
    assert_eq!(shown.steps[1].attempts, 2);
    assert_eq!(
        shown.steps[1].detail.as_deref(),
        Some("Waiting for an answer")
    );
}

fn question() -> serde_json::Value {
    json!({"runId": "run-1", "name": "approve", "kind": "approval",
    "askedAt": "2026-12-06T09:10:00.000Z", "thread": null,
    "request": {"title": "Ship it?", "choices": [
        {"value": "yes", "description": "Release now", "requireReason": false},
        {"value": "no", "description": null, "requireReason": true},
    ]}})
}

async fn client_for(
    reply: impl Fn(&str, &serde_json::Value, &str) -> Vec<tokio_tungstenite::tungstenite::Message>
    + Send
    + 'static,
) -> (Fake, crate::t3::Client) {
    let fake = Fake::start(reply).await;
    let client =
        crate::t3::Client::connect(&fake.origin, || Box::pin(async { Ok("token".to_owned()) }))
            .await
            .unwrap();
    (fake, client)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_inbox_reads_the_runs_and_the_questions_waiting_on_you() {
    let (_, client) = client_for(move |tag, _, id| match tag {
        "workflows.subscribe" => vec![super::fake_t3::chunk(
            id,
            vec![json!({"runs": [run_of("run-1", "waiting", None)],
                "workflows": [], "questions": [question()],
                "definition": {"revision": 1, "problem": null}})],
        )],
        other => panic!("the inbox asked T3 for {other}"),
    })
    .await;
    let inbox = inbox(&client).await.unwrap();
    assert_eq!(inbox.runs.len(), 1);
    let asked = &inbox.questions[0];
    assert_eq!(
        (asked.run_id.as_str(), asked.name.as_str()),
        ("run-1", "approve")
    );
    assert_eq!(asked.title, "Ship it?");
    assert_eq!(asked.choices[0].value, "yes");
    assert_eq!(asked.choices[0].description.as_deref(), Some("Release now"));
    assert!(asked.choices[1].require_reason);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_inbox_t3_never_sent_is_an_error_and_not_an_empty_one() {
    let (_, client) = client_for(|_, _, id| vec![ok(id, serde_json::Value::Null)]).await;
    assert!(inbox(&client).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_is_answered_resumed_and_cancelled_on_t3() {
    let (fake, client) = client_for(move |tag, _, id| match tag {
        "workflows.answer" | "workflows.resume" | "workflows.cancel" => {
            vec![ok(id, serde_json::Value::Null)]
        }
        other => panic!("the run page asked T3 for {other}"),
    })
    .await;
    answer(&client, "run-1", "approve", "no", Some("Not ready"))
        .await
        .unwrap();
    resume(&client, "run-1").await.unwrap();
    cancel(&client, "run-1").await.unwrap();
    assert_eq!(
        fake.payloads("workflows.answer"),
        vec![json!({"runId": "run-1", "name": "approve", "choice": "no", "reason": "Not ready"})]
    );
    assert_eq!(
        fake.payloads("workflows.resume"),
        vec![json!({"runId": "run-1"})]
    );
    assert_eq!(
        fake.payloads("workflows.cancel"),
        vec![json!({"runId": "run-1"})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_detail_says_why_it_paused_and_how_far_a_queued_step_waits() {
    let mut paused = run_of("run-1", "paused", None);
    paused["resumesAt"] = json!("2026-12-06T10:00:00.000Z");
    let detail = json!({"run": paused, "references": [], "questions": [question()],
        "steps": [{"name": "deploy", "kind": "queue", "status": "running", "attempts": 1,
            "detail": null, "ahead": 2, "startedAt": "2026-12-06T09:00:00.000Z",
            "endedAt": null}]});
    let (_, client) = client_for(move |tag, _, id| match tag {
        "workflows.get" => vec![ok(id, detail.clone())],
        other => panic!("the run page asked T3 for {other}"),
    })
    .await;
    let shown = run(&client, "run-1").await.unwrap();
    assert_eq!(
        shown.resumes_at.as_deref(),
        Some("2026-12-06T10:00:00.000Z")
    );
    assert!(!shown.retired);
    assert_eq!(shown.steps[0].ahead, Some(2));
    assert_eq!(shown.questions[0].title, "Ship it?");
}

#[tokio::test(flavor = "multi_thread")]
async fn definitions_are_read_saved_and_deleted_with_t3s_problems() {
    let (fake, client) = client_for(move |tag, _, id| match tag {
        "workflows.getDefinition" => vec![ok(
            id,
            json!({"directory": "/home/.t3/workflows", "single": false, "problems": [],
                "files": [{"name": "release.ts", "source": "export default 1",
                    "workflows": ["release@1"],
                    "problems": [{"message": "Unexpected token", "file": "release.ts", "line": 3}]}]}),
        )],
        "workflows.saveDefinition" => vec![ok(
            id,
            json!({"changed": true, "problems": [{"message": "Saved, but broken", "line": 1}]}),
        )],
        "workflows.deleteDefinition" => vec![ok(
            id,
            json!({"changed": false, "problems": [{"message": "Still used"}]}),
        )],
        other => panic!("the editor asked T3 for {other}"),
    })
    .await;
    let read = definitions(&client).await.unwrap();
    assert_eq!(read.directory, "/home/.t3/workflows");
    assert_eq!(read.files[0].workflows, ["release@1"]);
    assert_eq!(read.files[0].problems[0].line, Some(3));
    let saved = save_definition(&client, "release.ts", "export default 2")
        .await
        .unwrap();
    assert!(saved.changed);
    assert_eq!(saved.problems[0].message, "Saved, but broken");
    let deleted = delete_definition(&client, "release.ts").await.unwrap();
    assert!(!deleted.changed);
    assert_eq!(deleted.problems[0].message, "Still used");
    assert_eq!(
        fake.payloads("workflows.saveDefinition"),
        vec![json!({"name": "release.ts", "source": "export default 2"})]
    );
    assert_eq!(
        fake.payloads("workflows.deleteDefinition"),
        vec![json!({"name": "release.ts"})]
    );
}
