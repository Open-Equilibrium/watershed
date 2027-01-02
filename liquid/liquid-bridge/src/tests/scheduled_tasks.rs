use meta_harness_core::{
    AddedRoutine, Automation, Delivery, FilterTest, MissingRoutines, ModelChoice, Permissions,
    RunStatus, Schedule, ScheduleKind, ScheduledTask, ScheduledTasks, Secret, SignatureEdit,
    TaskDestination, TaskSetup, TaskWorkspace, WebhookDelivery, WebhookFilter, WebhookRequest,
    WebhookSettings, WebhookSignature,
};

use crate::api::agents::BridgeAddedRoutine;
use crate::api::scheduled_tasks::{
    BridgeScheduledTasks, BridgeSignatureEdit, BridgeTaskEdit, BridgeWebhookRequest, told_if_lost,
};
use crate::api::session::BridgeSecretValue;
use crate::api::shown::{decode_name, encode_name};
use crate::mirror::Mirror;

#[test]
fn a_task_shows_hidden_characters_and_saving_it_unchanged_keeps_them() {
    let task = ScheduledTask {
        automation: Automation {
            id: "t1".into(),
            created_at: String::new(),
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
            last_run_ms: Some(500),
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
            signature: Some(WebhookSignature {
                header: "x-sig\u{200b}nature".into(),
                encoding: "hex".into(),
                prefix: "v\u{200b}1=".into(),
            }),
            filters: vec![WebhookFilter {
                path: "body.action".into(),
                test: FilterTest::In,
                values: vec!["open\u{200b}ed".into()],
            }],
        }),
    };
    let mut list: BridgeScheduledTasks = ScheduledTasks {
        time_zone: None,
        tasks: vec![task.clone()],
        may_miss: vec![MissingRoutines {
            agent: "agent-1".into(),
            title: "news\u{202e}bot".into(),
            unfinished: true,
        }],
        waiting: Vec::new(),
        outside: 0,
    }
    .mirror();
    assert_wire!(
        list.may_miss.remove(0),
        "agent-1".to_owned(),
        "news<U+202E>bot".to_owned(),
        true
    );
    let shown = list.tasks.remove(0);
    assert_eq!(shown.automation.title, "Night<U+202E>ly");
    assert_eq!(shown.prompt, "one\ntw<U+200B>o");
    assert_eq!(shown.failure.as_deref(), Some("No<U+202E> model"));
    let setup = shown.setup.unwrap();
    let WebhookSettings { signature, filters } = shown.webhook.unwrap();
    let signature = signature.map(|sent| WebhookSignature {
        header: decode_name(encode_name(sent.header)),
        prefix: decode_name(encode_name(sent.prefix)),
        ..sent
    });
    assert_eq!(signature.as_ref().unwrap().prefix, "v<U+200B>1=");
    let secret = BridgeSecretValue {
        field: "signature".into(),
        value: "fake<U+200B>secret".into(),
    };
    let crossed = |filter: WebhookFilter| WebhookFilter {
        values: (filter.values.into_iter())
            .map(|value| decode_name(encode_name(value)))
            .collect(),
        ..filter
    };
    let filters: Vec<_> = filters.into_iter().map(crossed).collect();
    assert_eq!(filters[0].values, ["open<U+200B>ed"]);
    let saved = BridgeTaskEdit {
        title: Some(shown.automation.title),
        prompt: Some(shown.prompt),
        schedule: Some(shown.automation.schedule),
        delivery: shown.automation.delivery,
        filters: Some(filters),
        signature: Some(BridgeSignatureEdit {
            check: signature,
            secret: Some(secret),
        }),
        project: Some(setup.project),
        destination: Some(setup.destination),
        workspace: Some(setup.workspace),
        model: Some(setup.model),
        permissions: Some(setup.permissions),
    };
    assert!(!format!("{saved:?}").contains("fake"), "{saved:?}");
    let saved = saved.to_core().unwrap();
    assert_eq!(saved.title, Some(task.automation.title));
    assert_eq!(saved.prompt, Some(task.prompt));
    assert_eq!(saved.schedule, Some(task.automation.schedule));
    assert_eq!(saved.delivery, task.automation.delivery);
    let setup = task.setup.unwrap();
    let webhook = task.webhook.unwrap();
    assert_eq!(saved.filters, Some(webhook.filters));
    let typed = Secret::from("fake<U+200B>secret".to_owned());
    let check = SignatureEdit::Check {
        signature: webhook.signature.unwrap(),
        secret: Some(typed),
    };
    assert_eq!(saved.signature, Some(check));
    let removed = BridgeSignatureEdit {
        check: None,
        secret: None,
    };
    assert_eq!(removed.to_core(), SignatureEdit::Remove);
    assert_eq!(saved.project, Some(setup.project));
    assert_eq!(saved.destination, Some(setup.destination));
    assert_eq!(saved.workspace, Some(setup.workspace));
    assert_eq!(saved.model, Some(setup.model));
    assert_eq!(saved.permissions, None);
}

#[test]
fn a_lost_answer_to_a_signing_secret_says_that_it_is_unknown_whether_it_was_saved() {
    for side in ["T3", "Meta-Harness"] {
        let lost =
            format!("{side} closed the connection before it answered; the call was not sent again");
        let told = told_if_lost(lost.clone(), true);
        assert!(
            told.contains("unknown") && told.contains("signing secret") && told.contains("saved")
        );
        assert_eq!(told_if_lost(lost.clone(), false), lost);
    }
    let refused = "Schedule task not found.".to_owned();
    assert_eq!(told_if_lost(refused.clone(), true), refused);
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
