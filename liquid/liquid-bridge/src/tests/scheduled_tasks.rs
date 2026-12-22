use meta_harness_core::{
    AddedRoutine, Automation, Delivery, FilterTest, ModelChoice, Permissions, RunStatus, Schedule,
    ScheduleKind, ScheduledTask, Secret, TaskDestination, TaskSetup, TaskWorkspace,
    WebhookDelivery, WebhookFilter, WebhookRequest, WebhookSettings,
};

use crate::api::agents::BridgeAddedRoutine;
use crate::api::scheduled_tasks::{BridgeScheduledTask, BridgeTaskEdit, BridgeWebhookRequest};
use crate::mirror::Mirror;

#[test]
fn a_task_shows_hidden_characters_and_saving_it_unchanged_keeps_them() {
    let task = ScheduledTask {
        automation: Automation {
            id: "t1".into(),
            title: "Night\u{202e}ly".into(),
            schedule: Schedule {
                kind: ScheduleKind::FixedTime,
                every_ms: None,
                time_of_day: Some("07:30".into()),
                weekdays: vec![1, 5],
                run_at: None,
            },
            enabled: true,
            runtime_mode: "full-access".into(),
            next_run_ms: None,
            last_run: RunStatus::Failed,
            blocked_by_policy: None,
            delivery: Some(Delivery::SteerOrStart),
        },
        prompt: "one\ntw\u{200b}o".into(),
        thread: Some("thread-1".into()),
        failure: Some("No\u{202e} model".into()),
        setup: Some(TaskSetup {
            project: "project-1".into(),
            destination: TaskDestination::FreshSession,
            workspace: TaskWorkspace::NewWorktree {
                base: "main".into(),
                from_origin: true,
            },
            model: ModelChoice {
                instance: "codex".into(),
                model: "gpt".into(),
                options: Vec::new(),
            },
            permissions: Permissions::Auto,
        }),
        webhook: Some(WebhookSettings {
            signature: None,
            filters: vec![WebhookFilter {
                path: "body.action".into(),
                test: FilterTest::In,
                values: vec!["open\u{200b}ed".into()],
            }],
        }),
    };
    let shown: BridgeScheduledTask = task.clone().mirror();
    assert_eq!(shown.automation.title, "Night<U+202E>ly");
    assert_eq!(shown.prompt, "one\ntw<U+200B>o");
    assert_eq!(shown.failure.as_deref(), Some("No<U+202E> model"));
    let setup = shown.setup.unwrap();
    let filters = shown.webhook.unwrap().filters;
    assert_eq!(filters[0].values, ["open<U+200B>ed"]);
    let saved = BridgeTaskEdit {
        title: Some(shown.automation.title),
        prompt: Some(shown.prompt),
        schedule: Some(shown.automation.schedule),
        delivery: shown.automation.delivery,
        filters: Some(filters),
        project: Some(setup.project),
        destination: Some(setup.destination),
        workspace: Some(setup.workspace),
        model: Some(setup.model),
        permissions: Some(setup.permissions),
    }
    .to_core()
    .unwrap();
    assert_eq!(saved.title, Some(task.automation.title));
    assert_eq!(saved.prompt, Some(task.prompt));
    assert_eq!(saved.schedule, Some(task.automation.schedule));
    assert_eq!(saved.delivery, task.automation.delivery);
    let setup = task.setup.unwrap();
    assert_eq!(saved.filters, Some(task.webhook.unwrap().filters));
    assert_eq!(saved.project, Some(setup.project));
    assert_eq!(saved.destination, Some(setup.destination));
    assert_eq!(saved.workspace, Some(setup.workspace));
    assert_eq!(saved.model, Some(setup.model));
    assert_eq!(saved.permissions, Some(setup.permissions));
}

#[test]
fn a_webhook_address_and_what_was_sent_to_it_stay_out_of_debug_output() {
    let added: BridgeAddedRoutine = AddedRoutine {
        id: "t1".into(),
        webhook: Some(Secret::from("http://mini/api/hooks/t1/token-1".to_owned())),
    }
    .mirror();
    assert!(added.webhook.as_ref().unwrap().ends_with("token-1"));
    assert!(!format!("{added:?}").contains("token-1"));
    let request: BridgeWebhookRequest = WebhookRequest {
        delivery: WebhookDelivery {
            id: "d1".into(),
            received_ms: Some(1),
            method: "POST".into(),
            outcome: "accepted".into(),
            signature_verified: true,
            pending: false,
            missing: Vec::new(),
            error: None,
        },
        query: "private".into(),
        headers: vec![("x-event".into(), "private".into())],
        body: "pri\u{202e}vate private".into(),
        truncated: false,
        prompt: Some("private".into()),
    }
    .mirror();
    assert_eq!(request.body, "pri<U+202E>vate private");
    assert!(!format!("{request:?}").contains("private"));
}
