use meta_harness_core::{WorkflowRunSummary, WorkflowStepEntry};

use crate::api::workflows::{BridgeWorkflowRun, BridgeWorkflowStep, run_summary, step_entry};

#[test]
fn a_workflow_run_and_its_step_cross_with_their_text_and_hidden_characters_written_out() {
    let run = run_summary(WorkflowRunSummary {
        run_id: "run-1".to_owned(),
        workflow: "triage".to_owned(),
        title: "Triage\u{200b}login".to_owned(),
        status: "paused".to_owned(),
        detail: Some("Waiting\u{202e}for you".to_owned()),
        started: "2026-12-06T09:00:00.000Z".to_owned(),
        updated: "2026-12-06T09:30:00.000Z".to_owned(),
        ended: None,
    });
    assert_eq!(
        run,
        BridgeWorkflowRun {
            run_id: "run-1".to_owned(),
            workflow: "triage".to_owned(),
            title: "Triage<U+200B>login".to_owned(),
            status: "paused".to_owned(),
            detail: Some("Waiting<U+202E>for you".to_owned()),
            started: "2026-12-06T09:00:00.000Z".to_owned(),
            updated: "2026-12-06T09:30:00.000Z".to_owned(),
            ended: None,
        }
    );
    let step = step_entry(WorkflowStepEntry {
        name: "review\u{200b}".to_owned(),
        kind: "ask".to_owned(),
        status: "running".to_owned(),
        attempts: 2,
        detail: None,
    });
    assert_eq!(
        step,
        BridgeWorkflowStep {
            name: "review<U+200B>".to_owned(),
            kind: "ask".to_owned(),
            status: "running".to_owned(),
            attempts: 2,
            detail: None,
        }
    );
}
