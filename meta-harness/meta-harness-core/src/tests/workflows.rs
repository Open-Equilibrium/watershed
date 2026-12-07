use serde_json::json;

use super::fake_t3::{Fake, chunk, ok};
use crate::host::workflows::{run, runs};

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
async fn the_workflow_runs_are_the_first_snapshot_t3_sends_for_the_subscription() {
    let snapshot = json!({
        "workflows": [], "questions": [],
        "runs": [run_of("run-1", "running", None), run_of("run-2", "completed", Some("2026-12-06T10:00:00.000Z"))],
    });
    let fake = Fake::start(move |tag, _, id| match tag {
        "workflows.subscribe" => vec![chunk(id, vec![snapshot.clone()])],
        other => panic!("the workflows page asked T3 for {other}"),
    })
    .await;
    let client =
        crate::t3::Client::connect(&fake.origin, || Box::pin(async { Ok("token".to_owned()) }))
            .await
            .unwrap();
    let listed = runs(&client).await.unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].run_id, "run-1");
    assert_eq!(listed[0].title, "Triage run-1");
    assert_eq!(listed[0].status, "running");
    assert_eq!(listed[0].ended, None);
    assert_eq!(listed[1].status, "completed");
    assert_eq!(listed[1].ended.as_deref(), Some("2026-12-06T10:00:00.000Z"));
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
