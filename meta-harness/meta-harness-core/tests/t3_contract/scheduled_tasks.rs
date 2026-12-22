use super::*;

use meta_harness_core::{
    FilterTest, NewTask, TaskDestination, TaskSetup, TaskWorkspace, WebhookDelivery, WebhookFilter,
};

const SIGNING: &str = "contract-signing-secret";

fn webhook(project: String) -> NewTask {
    let hourly = every_hour("Triage", "Handle {{body.title}}");
    NewTask {
        title: hourly.title,
        prompt: hourly.prompt,
        schedule: Schedule {
            kind: ScheduleKind::Webhook,
            every_ms: None,
            ..hourly.schedule
        },
        delivery: Delivery::Queue,
        filters: vec![action("opened")],
        setup: TaskSetup {
            project,
            destination: TaskDestination::NewThread,
            workspace: TaskWorkspace::Checkout,
            model: model(),
            permissions: Permissions::AutoAcceptEdits,
        },
    }
}

fn action(value: &str) -> WebhookFilter {
    WebhookFilter {
        path: "body.action".to_owned(),
        test: FilterTest::Equals,
        values: vec![value.to_owned()],
    }
}

async fn post(address: &str, action: &str) -> u16 {
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let body = json!({"action": action, "title": "Broken link"}).to_string();
    let sent = client
        .post(address)
        .header("content-type", "application/json")
        .body(body)
        .send();
    sent.await.unwrap().status().as_u16()
}

async fn delivered(host: &remote::Host, id: &str, count: usize) -> Vec<WebhookDelivery> {
    settle("the request is listed", async || {
        let listed = host.task_deliveries(id).await.unwrap();
        (listed.len() >= count).then_some(listed)
    })
    .await
}

pub(crate) async fn without_an_agent(host: &remote::Host, home: &Path) {
    let dir = tempdir::Dir::new();
    let repo = dir.path().join("triaged");
    seed_repo(&repo);
    let project = host.project(&repo).await.unwrap();
    let root = repo.canonicalize().unwrap();
    let offered = host.task_projects().await.unwrap().into_iter();
    let offered = offered
        .filter(|project| Path::new(&project.root).canonicalize().ok().as_ref() == Some(&root))
        .collect::<Vec<_>>();
    let [listed] = offered.as_slice() else {
        panic!("one project is offered: {offered:?}");
    };

    let added = host.add_task(webhook(listed.id.clone())).await.unwrap();
    let id = added.id.as_str();
    let live = async || {
        let tasks = host.watch_scheduled_tasks().await.unwrap().current();
        let mut tasks = tasks.into_iter();
        tasks.find(|task| task.automation.id == id).unwrap()
    };
    let task = live().await;
    assert_eq!(task.setup, Some(webhook(listed.id.clone()).setup));
    assert_eq!(task.webhook.unwrap().filters, [action("opened")]);
    let address = added.webhook.unwrap();
    assert_eq!(host.task_webhook(id).await.unwrap(), address);

    assert!(post(&address, "closed").await < 300);
    let filtered = delivered(host, id, 1).await.remove(0);
    assert_eq!(filtered.outcome, "filtered");
    assert_eq!(project.threads().await.unwrap(), []);

    assert!(post(&address, "opened").await < 300);
    let ran = settle("the request runs the task", async || {
        let mut listed = host.task_deliveries(id).await.unwrap().into_iter();
        listed.find(|delivery| delivery.outcome == "accepted")
    })
    .await;
    let request = host.task_request(id, &ran.id).await.unwrap();
    assert!(request.body.contains("Broken link"));
    let prompt = request.prompt.unwrap();
    assert!(prompt.contains("Broken link"), "{prompt}");
    assert!(prompt.contains("untrusted data"), "{prompt}");
    let run = settle("the run starts a thread", async || {
        project.threads().await.unwrap().pop()
    })
    .await;
    let run = project.open(&run.id).await.unwrap();
    let record = run.record().await.unwrap();
    assert_eq!(record["thread"]["runtimeMode"], "auto-accept-edits");

    let mut signed = t3_tasks(home).await.into_iter();
    let mut signed = signed.find(|task| task["id"] == id).unwrap();
    signed["schedule"]["signature"] = json!({
        "header": "x-signature", "encoding": "hex", "prefix": "", "secret": SIGNING,
    });
    t3_call(home, "scheduledTasks.upsert", signed).await;
    let edit = TaskEdit {
        filters: Some(vec![action("reopened")]),
        destination: Some(TaskDestination::FreshSession),
        permissions: Some(Permissions::Supervised),
        ..TaskEdit::default()
    };
    let changed = host.change_task(id, TaskChange::Edit(edit.into())).await;
    assert_eq!(changed.unwrap(), None);
    let task = live().await;
    let setup = task.setup.as_ref().unwrap();
    assert_eq!(setup.destination, TaskDestination::FreshSession);
    assert_eq!(setup.permissions, Permissions::Supervised);
    assert_eq!(setup.model, model());
    let checked = task.webhook.as_ref().unwrap();
    assert_eq!(checked.filters, [action("reopened")]);
    assert_eq!(checked.signature.as_ref().unwrap().header, "x-signature");
    assert!(!json!(task).to_string().contains(SIGNING));
    assert!(post(&address, "reopened").await >= 400);
    let refused = delivered(host, id, 3).await;
    assert!(
        refused
            .iter()
            .any(|delivery| delivery.outcome == "rejected_signature"),
        "an edit keeps the signature check: {refused:?}"
    );

    let renewed = host.renew_task_webhook(id).await.unwrap();
    assert_ne!(renewed, address);
    assert_eq!(post(&address, "opened").await, 404);
    assert_eq!(host.task_webhook(id).await.unwrap(), renewed);
    host.change_task(id, TaskChange::Delete).await.unwrap();
}
