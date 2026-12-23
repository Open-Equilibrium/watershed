use super::*;

use meta_harness_core::{
    FilterTest, SignatureEdit, TaskDestination, TaskSetup, TaskWorkspace, WebhookDelivery,
    WebhookFilter, WebhookSignature,
};

const SIGNING: &str = "fake-signing-secret";
const REPLACED: &str = "fake-replaced-secret";

fn webhook(project: String) -> NewTask {
    let hourly = every_hour("Triage", "Handle {{body.title}}");
    NewTask {
        id: Some("contract-webhook".to_owned()),
        title: hourly.title,
        prompt: hourly.prompt,
        schedule: Schedule {
            kind: ScheduleKind::Webhook,
            every_ms: None,
            ..hourly.schedule
        },
        delivery: Delivery::Queue,
        filters: vec![action("opened")],
        signature: None,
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
    post_signed(address, action, None).await
}

async fn post_signed(address: &str, action: &str, secret: Option<&str>) -> u16 {
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let body = json!({"action": action, "title": "Broken link"}).to_string();
    let mut sent = client
        .post(address)
        .header("content-type", "application/json");
    if let Some(secret) = secret {
        sent = sent.header("x-signature", hmac_sha256(secret, &body));
    }
    sent.body(body).send().await.unwrap().status().as_u16()
}

fn hmac_sha256(secret: &str, body: &str) -> String {
    use sha2::{Digest, Sha256};
    let keyed = |pad: u8, text: &[u8]| {
        let mut key = [pad; 64];
        for (byte, secret) in key.iter_mut().zip(secret.bytes()) {
            *byte ^= secret;
        }
        Sha256::new()
            .chain_update(key)
            .chain_update(text)
            .finalize()
    };
    let digest = keyed(0x5c, &keyed(0x36, body.as_bytes()));
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn check(secret: Option<&str>) -> TaskEdit {
    TaskEdit {
        signature: Some(SignatureEdit::Check {
            signature: WebhookSignature {
                header: "x-signature".to_owned(),
                encoding: "hex".to_owned(),
                prefix: String::new(),
            },
            secret: secret.map(|secret| Secret::from(secret.to_owned())),
        }),
        ..TaskEdit::default()
    }
}

async fn delivered(host: &remote::Host, id: &str, count: usize) -> Vec<WebhookDelivery> {
    settle("the request is listed", async || {
        let listed = host.task_deliveries(id).await.unwrap();
        (listed.len() >= count).then_some(listed)
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_webhook_task_runs_without_an_agent_and_changes_afterwards() {
    let dir = tempdir::Dir::new();
    let home = dir.path().join("t3");
    let (_, host) = &start_service(&home).await;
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
    let again = host.add_task(webhook(listed.id.clone())).await.unwrap();
    assert_eq!(again, added);
    let id = added.id.as_str();
    let saved = t3_tasks(&home).await;
    let same = saved.iter().filter(|task| task["title"] == "Triage");
    assert_eq!(same.count(), 1, "a repeated save makes no second task");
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

    let unset = TaskChange::Edit(check(None).into());
    assert_refused(host.change_task(id, unset).await, "needs a signing secret");
    let signed = TaskChange::Edit(check(Some(SIGNING)).into());
    host.change_task(id, signed).await.unwrap();
    assert!(post_signed(&address, "closed", Some(SIGNING)).await < 300);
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
    let refused = delivered(host, id, 4).await;
    assert!(
        refused
            .iter()
            .any(|delivery| delivery.outcome == "rejected_signature"),
        "an edit keeps the signature check: {refused:?}"
    );

    let continued = TaskEdit {
        destination: Some(TaskDestination::Continue),
        ..TaskEdit::default()
    };
    host.change_task(id, TaskChange::Edit(continued.into()))
        .await
        .unwrap();
    let still_checked = async |delivery: Delivery| {
        let task = live().await;
        assert_eq!(task.automation.delivery, Some(delivery));
        assert_eq!(task.webhook, Some(checked.clone()));
        assert!(post(&address, "closed").await >= 400);
        assert!(post_signed(&address, "closed", Some(REPLACED)).await >= 400);
        assert!(post_signed(&address, "closed", Some(SIGNING)).await < 300);
    };
    let steered = TaskChange::Delivery(Delivery::SteerOrStart);
    host.change_task(id, steered).await.unwrap();
    still_checked(Delivery::SteerOrStart).await;
    assert!(post_signed(&address, "reopened", Some(SIGNING)).await < 300);
    let bound = settle("the signed request binds a thread", async || {
        live().await.thread
    })
    .await;
    let bound = project.open(&bound).await.unwrap();
    bound
        .set_automation_delivery(id, Delivery::Queue)
        .await
        .unwrap();
    still_checked(Delivery::Queue).await;

    let replaced = TaskChange::Edit(check(Some(REPLACED)).into());
    host.change_task(id, replaced).await.unwrap();
    assert!(post_signed(&address, "closed", Some(SIGNING)).await >= 400);
    assert!(post_signed(&address, "closed", Some(REPLACED)).await < 300);
    let removed = TaskEdit {
        signature: Some(SignatureEdit::Remove),
        ..TaskEdit::default()
    };
    let removed = TaskChange::Edit(removed.into());
    host.change_task(id, removed).await.unwrap();
    let left = live().await.webhook.unwrap();
    assert_eq!(left.signature, None);
    assert_eq!(left.filters, [action("reopened")]);
    assert!(post(&address, "closed").await < 300);

    let renewed = host.renew_task_webhook(id).await.unwrap();
    assert_ne!(renewed, address);
    assert_eq!(post(&address, "opened").await, 404);
    assert_eq!(host.task_webhook(id).await.unwrap(), renewed);
    host.change_task(id, TaskChange::Delete).await.unwrap();
    moved_off_its_thread(host, &home, &listed.id).await;
}

async fn moved_off_its_thread(host: &remote::Host, home: &Path, project: &str) {
    let dir = tempdir::Dir::new();
    let repo = dir.path().join("moved-to");
    seed_repo(&repo);
    host.project(&repo).await.unwrap();
    let projects = host.task_projects().await.unwrap();
    let other = projects.iter().find(|project| project.title == "moved-to");
    let other = other.unwrap().id.clone();
    let mut task = webhook(project.to_owned());
    task.id = Some("contract-moved".to_owned());
    task.schedule = every_hour("", "").schedule;
    task.filters = Vec::new();
    task.prompt = "Go".to_owned();
    task.setup.destination = TaskDestination::Continue;
    let id = host.add_task(task).await.unwrap().id;
    let stored = async || {
        let tasks = t3_tasks(home).await;
        tasks.into_iter().find(|task| task["id"] == *id).unwrap()
    };
    let bound = async || {
        host.change_task(&id, TaskChange::RunNow).await.unwrap();
        settle("the run binds a thread", async || {
            stored().await["threadId"].as_str().map(str::to_owned)
        })
        .await
    };
    let first = bound().await;
    let edit = async |edit: TaskEdit| {
        let changed = host.change_task(&id, TaskChange::Edit(edit.into())).await;
        changed.unwrap();
        stored().await["threadId"].clone()
    };
    let to = |destination| TaskEdit {
        destination: Some(destination),
        ..TaskEdit::default()
    };
    assert_eq!(edit(to(TaskDestination::FreshSession)).await, first);
    let moved = TaskEdit {
        project: Some(other),
        ..TaskEdit::default()
    };
    assert!(edit(moved).await.is_null());
    assert_ne!(bound().await, first);
    assert!(edit(to(TaskDestination::NewThread)).await.is_null());
    assert!(edit(to(TaskDestination::Continue)).await.is_null());
    host.change_task(&id, TaskChange::Delete).await.unwrap();
}
