use serde_json::json;

use crate::host::scheduled_tasks::{
    Changed, address, edited, projects, request, scheduled_task, touched,
};
use crate::{
    AddedRoutine, Delivery, FilterTest, ModelChoice, NewTask, Permissions, RunStatus, Schedule,
    ScheduleKind, Secret, SignatureEdit, TaskDestination, TaskEdit, TaskProject, TaskSetup,
    TaskWorkspace, WebhookFilter, WebhookSignature,
};

#[test]
fn a_task_names_the_thread_it_continues_and_why_its_last_run_failed() {
    let task = |mode: &str| {
        scheduled_task(&json!({
            "id": "t1", "title": "Morning", "prompt": "Check the feeds.", "enabled": true,
            "schedule": {"type": "interval", "everyMs": 60000}, "threadId": "thread-1",
            "threadMode": mode, "sendMode": "auto", "lastRunStatus": "failed",
            "lastRunError": "No model",
        }))
        .unwrap()
    };
    let bound = task("continue");
    assert_eq!(bound.prompt, "Check the feeds.");
    assert_eq!(bound.thread.as_deref(), Some("thread-1"));
    assert_eq!(bound.failure.as_deref(), Some("No model"));
    assert_eq!(bound.automation.last_run, RunStatus::Failed);
    assert_eq!(bound.automation.delivery, Some(Delivery::SteerOrStart));
    let fresh = task("new_thread");
    assert_eq!((fresh.thread, fresh.automation.delivery), (None, None));
}

fn unattended(schedule: serde_json::Value) -> serde_json::Value {
    json!({
        "id": "t1", "title": "Triage", "prompt": "Look at {{body}}", "enabled": true,
        "schedule": schedule, "projectId": "project-1", "threadId": null,
        "threadMode": "new_thread", "sendMode": "queue", "interactionMode": "default",
        "workspaceStrategy": {"type": "worktree", "baseRef": "main", "startFromOrigin": true},
        "modelSelection": {"instanceId": "codex", "model": "gpt", "options": []},
        "runtimeMode": "approval-required", "gateScript": "test -f go",
    })
}

fn signed() -> serde_json::Value {
    json!({
        "type": "webhook", "maxDeliveryAgeMinutes": 5, "dedupe": {"replayKey": "{{body.id}}"},
        "signature": {"header": "x-hub-signature-256", "encoding": "hex", "prefix": "sha256="},
        "filters": [
            {"path": "body.action", "op": "in", "value": ["opened", "reopened"]},
            {"path": "headers.x-event", "op": "exists"},
        ],
    })
}

fn model() -> ModelChoice {
    ModelChoice {
        instance: "codex".into(),
        model: "gpt".into(),
        options: Vec::new(),
    }
}

fn filter(path: &str, test: FilterTest, values: &[&str]) -> WebhookFilter {
    WebhookFilter {
        path: path.into(),
        test,
        values: values.iter().map(|value| (*value).to_owned()).collect(),
    }
}

#[test]
fn a_task_shows_what_its_runs_start_with_and_what_its_webhook_checks() {
    let task = scheduled_task(&unattended(signed())).unwrap();
    assert_eq!(
        task.setup,
        Some(TaskSetup {
            project: "project-1".into(),
            destination: TaskDestination::NewThread,
            workspace: TaskWorkspace::NewWorktree {
                base: "main".into(),
                from_origin: true,
            },
            model: model(),
            permissions: Permissions::Supervised,
        })
    );
    let webhook = task.webhook.unwrap();
    assert_eq!(webhook.signature.unwrap().header, "x-hub-signature-256");
    assert_eq!(
        webhook.filters,
        [
            filter("body.action", FilterTest::In, &["opened", "reopened"]),
            filter("headers.x-event", FilterTest::Exists, &[]),
        ]
    );
    let newer = json!({"type": "webhook", "filters": [{"path": "body", "op": "matches"}]});
    let newer = scheduled_task(&unattended(newer)).unwrap();
    assert_eq!(newer.webhook, None, "an unknown filter is never dropped");
    let mut mixed = signed();
    let filters = mixed["filters"].as_array_mut().unwrap();
    filters.push(json!({"path": "body", "op": "matches"}));
    let mixed = scheduled_task(&unattended(mixed)).unwrap();
    assert_eq!(mixed.webhook, None, "nor beside filters that are known");
}

#[test]
fn a_new_task_sends_its_project_model_permissions_and_workspace() {
    let mut task = NewTask {
        id: None,
        title: "Triage".into(),
        prompt: "Look at {{body}}".into(),
        schedule: Schedule {
            kind: ScheduleKind::Webhook,
            every_ms: None,
            time_of_day: None,
            weekdays: Vec::new(),
            run_at: None,
        },
        delivery: Delivery::Queue,
        filters: vec![filter("body.action", FilterTest::Equals, &["opened"])],
        signature: None,
        setup: TaskSetup {
            project: "project-1".into(),
            destination: TaskDestination::FreshSession,
            workspace: TaskWorkspace::Worktree {
                path: "/work/acme".into(),
            },
            model: model(),
            permissions: Permissions::AutoAcceptEdits,
        },
    };
    assert_eq!(
        task.to_t3(),
        json!({
            "title": "Triage", "prompt": "Look at {{body}}", "enabled": true,
            "schedule": {"type": "webhook", "filters": [
                {"path": "body.action", "op": "equals", "value": "opened"},
            ]},
            "projectId": "project-1", "threadId": null, "threadMode": "fresh_session",
            "sendMode": "queue", "interactionMode": "default",
            "workspaceStrategy": {"type": "existing_worktree", "worktreePath": "/work/acme"},
            "modelSelection": {"instanceId": "codex", "model": "gpt", "options": []},
            "runtimeMode": "auto-accept-edits",
        })
    );
    task.id = Some("task-1".into());
    assert_eq!(task.to_t3()["id"], "task-1");
    task.signature = Some(check("x-signature", Some(" fake-signing-secret ")));
    let sent = &task.to_t3()["schedule"]["signature"];
    assert_eq!(
        *sent,
        json!({
            "header": "x-signature", "encoding": "hex", "prefix": "sha256=",
            "secret": "fake-signing-secret",
        })
    );
}

#[test]
fn editing_only_filters_leaves_what_the_agent_changed_in_the_schedule_unabsorbed() {
    let before = unattended(signed());
    let mut live = before.clone();
    live["schedule"]["maxDeliveryAgeMinutes"] = json!(60);
    let absorbed = |filters: Vec<WebhookFilter>, mut baseline: Vec<serde_json::Value>| {
        let edit = TaskEdit {
            filters: Some(filters),
            ..TaskEdit::default()
        };
        let touched = touched(&live, edit).unwrap();
        let mut saved = edited(&live, &touched);
        let schedule = saved["schedule"].as_object_mut().unwrap();
        schedule.retain(|key, value| key != "filters" || value != &json!([]));
        Changed::saved(touched, &saved).absorb("t1", &mut baseline);
        baseline.remove(0)
    };
    let mut expected = before.clone();
    expected["schedule"]["filters"] =
        json!([{"path": "body.kind", "op": "equals", "value": "bug"}]);
    let bug = filter("body.kind", FilterTest::Equals, &["bug"]);
    assert_eq!(absorbed(vec![bug.clone()], vec![before.clone()]), expected);
    let schedule = expected["schedule"].as_object_mut().unwrap();
    schedule.remove("filters");
    assert_eq!(absorbed(Vec::new(), vec![before]), expected);
    let hourly = unattended(json!({"type": "interval", "everyMs": 3_600_000}));
    assert_eq!(absorbed(vec![bug], vec![hourly.clone()]), hourly);
}

fn check(header: &str, secret: Option<&str>) -> SignatureEdit {
    SignatureEdit::Check {
        signature: WebhookSignature {
            header: header.into(),
            encoding: "hex".into(),
            prefix: "sha256=".into(),
        },
        secret: secret.map(|secret| Secret::from(secret.to_owned())),
    }
}

#[test]
fn a_signature_is_set_replaced_and_removed_and_its_secret_only_reaches_the_save() {
    let before = unattended(signed());
    let mut live = before.clone();
    live["schedule"]["maxDeliveryAgeMinutes"] = json!(60);
    let edit = |signature| TaskEdit {
        signature: Some(signature),
        ..TaskEdit::default()
    };
    let save = |signature| {
        let touched = touched(&live, edit(signature)).unwrap();
        let sent = edited(&live, &touched);
        let mut saved = sent.clone();
        if let Some(signature) = saved["schedule"]["signature"].as_object_mut() {
            signature.remove("secret");
        }
        let mut baseline = vec![before.clone()];
        Changed::saved(touched, &saved).absorb("t1", &mut baseline);
        (
            sent["schedule"].clone(),
            baseline.remove(0)["schedule"].clone(),
        )
    };

    let shown = json!({"header": "x-signature", "encoding": "hex", "prefix": "sha256="});
    let (sent, baseline) = save(check("x-signature", None));
    assert_eq!(sent["signature"], shown);
    assert_eq!(sent["maxDeliveryAgeMinutes"], 60);
    assert_eq!(baseline["signature"], shown);
    assert_eq!(baseline["maxDeliveryAgeMinutes"], 5);
    let (sent, baseline) = save(check("x-signature", Some("fake-signing-secret")));
    assert_eq!(sent["signature"]["secret"], "fake-signing-secret");
    assert_eq!(baseline["signature"], shown);
    let (sent, _) = save(check("x-signature", Some(" ")));
    assert_eq!(sent["signature"], shown);
    let (sent, baseline) = save(SignatureEdit::Remove);
    assert_eq!(sent["signature"], json!(null));
    let mut unsigned = before["schedule"].clone();
    unsigned["signature"] = json!(null);
    assert_eq!(baseline, unsigned);

    let hourly = unattended(json!({"type": "interval", "everyMs": 3_600_000}));
    assert!(touched(&hourly, edit(check("x-signature", None))).is_err());
}

#[test]
fn a_task_that_moves_or_starts_new_threads_lets_go_of_its_thread() {
    let mut bound = unattended(json!({"type": "interval", "everyMs": 3_600_000}));
    bound["threadId"] = json!("thread-1");
    bound["threadMode"] = json!("continue");
    let sent = |task: &serde_json::Value, edit| {
        let sent = edited(task, &touched(task, edit).unwrap());
        (sent["threadId"].clone(), sent["unbindThread"] == true)
    };
    let project = |id: &str| TaskEdit {
        project: Some(id.into()),
        ..TaskEdit::default()
    };
    let to = |destination| TaskEdit {
        destination: Some(destination),
        ..TaskEdit::default()
    };
    let kept = (json!("thread-1"), false);
    let gone = (json!(null), true);
    assert_eq!(sent(&bound, project("project-1")), kept);
    assert_eq!(sent(&bound, to(TaskDestination::FreshSession)), kept);
    assert_eq!(sent(&bound, project("project-2")), gone);
    assert_eq!(sent(&bound, to(TaskDestination::NewThread)), gone);
    bound["threadMode"] = json!("new_thread");
    assert_eq!(sent(&bound, to(TaskDestination::Continue)), gone);
}

#[test]
fn an_edit_changes_only_what_it_names_and_keeps_the_signature() {
    let task = unattended(signed());
    let edit = TaskEdit {
        filters: Some(vec![filter("body.kind", FilterTest::NotEquals, &["test"])]),
        permissions: Some(Permissions::FullAccess),
        ..TaskEdit::default()
    };
    let mut expected = task.clone();
    expected["schedule"]["filters"] =
        json!([{"path": "body.kind", "op": "notEquals", "value": "test"}]);
    expected["runtimeMode"] = json!("full-access");
    expected["requireExisting"] = json!(true);
    assert_eq!(edited(&task, &touched(&task, edit).unwrap()), expected);

    let steer = |destination| TaskEdit {
        delivery: Some(Delivery::SteerOrStart),
        destination,
        ..TaskEdit::default()
    };
    assert!(touched(&task, steer(None)).is_err());
    assert!(touched(&task, steer(Some(TaskDestination::FreshSession))).is_err());
    let sent = touched(&task, steer(Some(TaskDestination::Continue))).unwrap();
    assert_eq!(
        json!(sent),
        json!({"sendMode": "auto", "threadMode": "continue"})
    );

    let hourly = unattended(json!({"type": "interval", "everyMs": 3_600_000}));
    let filters = TaskEdit {
        filters: Some(Vec::new()),
        ..TaskEdit::default()
    };
    assert!(touched(&hourly, filters).is_err());
}

#[test]
fn a_webhook_address_and_what_was_sent_to_it_stay_out_of_debug_output() {
    let hook = json!({"webhook": {"path": "/api/hooks/t1/token-1", "url": null}});
    let address = address(&hook, "http://mini.example:3773/").unwrap();
    assert_eq!(&*address, "http://mini.example:3773/api/hooks/t1/token-1");
    let added = AddedRoutine {
        id: "t1".into(),
        webhook: Some(address),
    };
    assert!(!format!("{added:?}").contains("token-1"));

    let request = request(&json!({
        "id": "d1", "receivedAt": "2026-12-22T09:00:00.000Z", "method": "POST",
        "outcome": "filtered", "signatureVerified": true, "missingFields": ["body.id"],
        "error": "No filter matched", "query": "key=private", "headers": {"x-event": "private"},
        "body": "private", "bodyTruncated": true, "renderedPrompt": "private",
    }))
    .unwrap();
    assert_eq!(request.delivery.outcome, "filtered");
    assert_eq!(request.delivery.missing, ["body.id"]);
    assert_eq!(request.headers, [("x-event".into(), "private".into())]);
    assert!(request.truncated);
    assert!(!format!("{request:?}").contains("private"));
}

#[test]
fn a_task_is_offered_the_projects_in_use_and_not_their_switched_off_providers() {
    let project = |id: &str, extra: (&str, serde_json::Value)| {
        let mut project = json!({"id": id, "title": id, "workspaceRoot": format!("/{id}")});
        project[extra.0] = extra.1;
        project
    };
    let shell = json!({"snapshot": {"projects": [
        project("acme", ("deletedAt", json!(null))),
        project("gone", ("deletedAt", json!("2026-12-01T00:00:00.000Z"))),
        project("stored", ("archivedAt", json!("2026-12-01T00:00:00.000Z"))),
    ]}});
    let settings = json!({"projectSettingsOverrides": {"acme": {"providerInstances": {
        "codex": {"enabled": false}, "claudeAgent": {"enabled": true},
    }}}});
    assert_eq!(
        projects(&shell, &settings),
        [TaskProject {
            id: "acme".into(),
            root: "/acme".into(),
            title: "acme".into(),
            switched_off: vec!["codex".into()],
        }]
    );
}
