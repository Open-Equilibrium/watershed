use meta_harness_core::{
    WorkflowChoice, WorkflowDefinitions, WorkflowFile, WorkflowProblem, WorkflowQuestion,
    WorkflowRunSummary, WorkflowStepEntry,
};

use crate::api::workflows::{
    BridgeWorkflowChoice, BridgeWorkflowDefinitions, BridgeWorkflowFile, BridgeWorkflowProblem,
    BridgeWorkflowQuestion, BridgeWorkflowRun, BridgeWorkflowStep,
};
use crate::mirror::Mirror;

#[test]
fn a_workflow_run_and_its_step_cross_with_their_text_and_hidden_characters_written_out() {
    let run = run_summary(WorkflowRunSummary {
        run_id: "run\u{200b}1".to_owned(),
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
            run_id: "run\u{200b}1".to_owned(),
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
        status: "queued".to_owned(),
        attempts: 2,
        detail: None,
        ahead: Some(3),
    });
    assert_eq!(
        step,
        BridgeWorkflowStep {
            name: "review<U+200B>".to_owned(),
            kind: "ask".to_owned(),
            status: "queued".to_owned(),
            attempts: 2,
            detail: None,
            ahead: Some(3),
        }
    );
}

#[test]
fn a_question_keeps_the_raw_ids_and_values_it_is_answered_with_and_shows_them_written_out() {
    let question = question_of(WorkflowQuestion {
        run_id: "run\u{200b}1".to_owned(),
        name: "approve\u{200b}".to_owned(),
        title: "Ship\u{202e} it?".to_owned(),
        choices: vec![WorkflowChoice {
            value: "no\u{200b}".to_owned(),
            description: Some("Hold\u{200b} it".to_owned()),
            require_reason: true,
        }],
        asked: "2026-12-06T09:00:00.000Z".to_owned(),
    });
    assert_eq!(
        question,
        BridgeWorkflowQuestion {
            run_id: "run\u{200b}1".to_owned(),
            name: "approve\u{200b}".to_owned(),
            title: "Ship<U+202E> it?".to_owned(),
            choices: vec![BridgeWorkflowChoice {
                value: "no\u{200b}".to_owned(),
                shown: "no<U+200B>".to_owned(),
                description: Some("Hold<U+200B> it".to_owned()),
                require_reason: true,
            }],
            asked: "2026-12-06T09:00:00.000Z".to_owned(),
        }
    );
}

#[test]
fn a_definition_file_keeps_its_raw_name_and_source_for_saving_and_shows_its_name_written_out() {
    let definitions = definitions_of(WorkflowDefinitions {
        directory: "/home/t3/workflows".to_owned(),
        single: false,
        files: vec![WorkflowFile {
            name: "ship\u{200b}.ts".to_owned(),
            source: "export default 1;\u{200b}\n".to_owned(),
            workflows: vec!["ship\u{200b}".to_owned()],
            problems: vec![WorkflowProblem {
                message: "Bad\u{202e}".to_owned(),
                line: Some(2),
            }],
        }],
        problems: vec![],
    });
    assert_eq!(
        definitions,
        BridgeWorkflowDefinitions {
            directory: "/home/t3/workflows".to_owned(),
            single: false,
            files: vec![BridgeWorkflowFile {
                name: "ship\u{200b}.ts".to_owned(),
                shown_name: "ship<U+200B>.ts".to_owned(),
                source: "export default 1;\u{200b}\n".to_owned(),
                workflows: vec!["ship<U+200B>".to_owned()],
                problems: vec![BridgeWorkflowProblem {
                    message: "Bad<U+202E>".to_owned(),
                    line: Some(2),
                }],
            }],
            problems: vec![],
        }
    );
}

fn run_summary(run: WorkflowRunSummary) -> BridgeWorkflowRun {
    run.mirror()
}

fn step_entry(step: WorkflowStepEntry) -> BridgeWorkflowStep {
    step.mirror()
}

fn question_of(question: WorkflowQuestion) -> BridgeWorkflowQuestion {
    question.mirror()
}

fn definitions_of(definitions: WorkflowDefinitions) -> BridgeWorkflowDefinitions {
    definitions.mirror()
}
