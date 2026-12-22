use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, fail, ok};
use super::within;
use crate::host::provider_setup::{
    InstallPhase, ProviderSetup, SetupClient, SignInPhase, SignInStep, SignIns, accept, cancel,
    cancel_install, follow, install, start,
};

const INSTALL: &str = "provider.install.subscribe";
const AUTH: &str = "provider.auth.subscribe";

fn here(name: &str) -> SetupClient {
    SetupClient {
        name: name.to_owned(),
        same_machine: true,
    }
}

fn away(name: &str) -> SetupClient {
    SetupClient {
        name: name.to_owned(),
        same_machine: false,
    }
}

fn idle_install() -> Value {
    json!({"driver": "codex", "operationId": null, "phase": "idle", "downloadedBytes": 0,
        "totalBytes": null, "version": null, "installedVersion": null, "canRemove": false,
        "message": null})
}

fn refusal(why: &str) -> Value {
    json!([{"_tag": "Fail", "error": {"_tag": "ProviderSetupError", "instanceId": "codex",
        "operation": "subscribe", "detail": why}}])
}

fn auth(phase: &str, interaction: Value) -> Value {
    json!({"instanceId": "codex", "phase": phase, "flowId": "flow-1", "authorizationUrl": null,
    "expiresAt": null, "message": null, "interaction": interaction, "methods": [
        {"id": "chatgpt", "name": "ChatGPT", "description": "Use your plan.", "type": "agent"},
        {"id": "apiKey", "name": "API key", "description": null, "type": "credentials"},
    ]})
}

fn browser(url: &str, extra: Value) -> Value {
    let mut interaction =
        json!({"type": "browser", "id": "i-1", "url": url, "requiresConsent": false});
    for (key, value) in extra.as_object().unwrap() {
        interaction[key] = value.clone();
    }
    interaction
}

async fn host_showing(state: Value) -> Fake {
    Fake::start(move |tag, _, id| match tag {
        INSTALL => vec![chunk(id, vec![idle_install()])],
        AUTH => vec![chunk(id, vec![state.clone()])],
        "provider.auth.start" => vec![ok(id, state.clone())],
        _ => vec![ok(id, json!({}))],
    })
    .await
}

async fn step(state: Value, client: &SetupClient) -> Option<SignInStep> {
    let fake = host_showing(state).await;
    let signs = SignIns::default();
    signs.claim("codex", client);
    let setup = follow(&fake.client().await, &signs, "codex", client)
        .await
        .unwrap();
    setup.current().sign_in.unwrap().step
}

#[tokio::test(flavor = "multi_thread")]
async fn an_install_reports_its_progress_and_why_it_failed() {
    let fake = host_showing(auth("idle", Value::Null)).await;
    let client = fake.client().await;
    let mut setup = follow(&client, &SignIns::default(), "codex", &here("liquid"))
        .await
        .unwrap();
    let first = setup.current();
    assert_eq!(first.install.unwrap().phase, InstallPhase::Idle);
    install(&client, "codex").await.unwrap();
    let mut running = idle_install();
    running["phase"] = json!("downloading");
    running["operationId"] = json!("op-1");
    running["downloadedBytes"] = json!(5);
    running["totalBytes"] = json!(20);
    fake.push(INSTALL, vec![running]);
    let shown = within("the progress", setup.changed()).await.unwrap();
    let progress = shown.install.unwrap();
    assert_eq!(
        (
            progress.phase,
            progress.downloaded_bytes,
            progress.total_bytes
        ),
        (InstallPhase::Downloading, 5, Some(20))
    );
    cancel_install(&client, "codex", progress.operation.as_deref().unwrap())
        .await
        .unwrap();
    let mut failed = idle_install();
    failed["phase"] = json!("failed");
    failed["message"] = json!("The Codex installer failed (exit code 1).");
    fake.push(INSTALL, vec![failed]);
    let shown = within("the failure", setup.changed()).await.unwrap();
    assert_eq!(
        shown.install.unwrap().message.as_deref(),
        Some("The Codex installer failed (exit code 1).")
    );
    assert_eq!(
        fake.payloads("provider.install.start"),
        [json!({"instanceId": "codex"})]
    );
    assert_eq!(
        fake.payloads("provider.install.cancel"),
        [json!({"instanceId": "codex", "operationId": "op-1"})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_shows_the_page_or_the_code_and_never_logs_either() {
    let page = "https://auth.openai.com/authorize?state=private";
    let client = here("liquid");
    let shown = step(auth("waiting", browser(page, json!({}))), &client).await;
    let Some(SignInStep::Browser { id, url, consent }) = &shown else {
        panic!("{shown:?}");
    };
    assert_eq!((&**id, &**url, *consent), ("i-1", page, false));
    assert!(!format!("{shown:?}").contains("private"));
    let code = json!({"type": "deviceCode", "id": "i-1", "url": "https://auth.openai.com/device",
        "userCode": "ABCD-1234"});
    let shown = step(auth("waiting", code), &away("ipad")).await;
    let Some(SignInStep::DeviceCode { url, code }) = &shown else {
        panic!("{shown:?}");
    };
    assert_eq!(
        (&**url, &**code),
        ("https://auth.openai.com/device", "ABCD-1234")
    );
    assert!(!format!("{shown:?}").contains("ABCD"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_that_needs_something_typed_is_named_and_carries_no_link() {
    let page = "https://claude.ai/oauth/authorize";
    let pasted = |kind: &str| json!({"acceptsCallback": true, "callbackKind": kind});
    for (interaction, client) in [
        (browser(page, pasted("code")), here("liquid")),
        (browser(page, pasted("url")), away("ipad")),
        (
            json!({"type": "credentials", "id": "i-1", "fields": [
                {"name": "apiKey", "label": "API key", "secret": true}]}),
            here("liquid"),
        ),
        (
            json!({"type": "terminal", "id": "i-1", "output": "Password:"}),
            here("liquid"),
        ),
    ] {
        let shown = step(auth("waiting", interaction.clone()), &client).await;
        assert_eq!(shown, Some(SignInStep::Typed), "{interaction}");
    }
    let local = browser(page, pasted("url"));
    let shown = step(auth("waiting", local), &here("liquid")).await;
    assert!(
        matches!(shown, Some(SignInStep::Browser { .. })),
        "{shown:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_page_opens_over_https_only() {
    for url in [
        "http://auth.example/authorize",
        "https://",
        "https://user:pass@auth.example/",
        "https://auth.example/a b",
    ] {
        let shown = step(auth("waiting", browser(url, json!({}))), &here("liquid")).await;
        assert_eq!(shown, Some(SignInStep::UnsafeLink), "{url}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_ways_to_sign_in_without_typing_are_offered() {
    let fake = host_showing(auth("idle", Value::Null)).await;
    let client = fake.client().await;
    let (signs, liquid) = (SignIns::default(), here("liquid"));
    let setup = follow(&client, &signs, "codex", &liquid).await.unwrap();
    let methods = setup.current().sign_in.unwrap().methods;
    assert_eq!(methods.len(), 1);
    assert_eq!((&*methods[0].id, &*methods[0].name), ("chatgpt", "ChatGPT"));
    let refused = start(&client, &signs, "codex", Some("apiKey"), &liquid).await;
    assert!(refused.unwrap_err().contains("typed"));
    assert!(fake.payloads("provider.auth.start").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_returns_to_this_machine_or_uses_a_code_for_a_paired_device() {
    let fake = host_showing(auth("idle", Value::Null)).await;
    let client = fake.client().await;
    let signs = SignIns::default();
    start(&client, &signs, "codex", Some("chatgpt"), &here("liquid"))
        .await
        .unwrap();
    start(&client, &signs, "codex", None, &away("ipad"))
        .await
        .unwrap();
    assert_eq!(
        fake.payloads("provider.auth.start"),
        [
            json!({"instanceId": "codex", "methodId": "chatgpt", "callbackMode": "server"}),
            json!({"instanceId": "codex", "callbackMode": "client"}),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_client_that_started_a_sign_in_sees_and_steers_it() {
    let page = "https://auth.openai.com/authorize";
    let fake = host_showing(auth(
        "waiting",
        browser(page, json!({"requiresConsent": true})),
    ))
    .await;
    let client = fake.client().await;
    let (signs, liquid) = (SignIns::default(), here("liquid"));
    signs.claim("codex", &liquid);
    for other in [here("other"), away("liquid")] {
        let shown = follow(&client, &signs, "codex", &other).await.unwrap();
        let sign_in = shown.current().sign_in.unwrap();
        assert_eq!(sign_in.phase, SignInPhase::Waiting);
        assert_eq!((sign_in.flow, sign_in.step), (None, None));
        assert_eq!(
            sign_in.message.as_deref(),
            Some("Sign-in is in progress in another client.")
        );
        for refused in [
            start(&client, &signs, "codex", None, &other).await,
            accept(&client, &signs, "codex", "flow-1", "i-1", &other).await,
            cancel(&client, &signs, "codex", "flow-1", &other).await,
        ] {
            assert!(refused.unwrap_err().contains("another client"));
        }
    }
    accept(&client, &signs, "codex", "flow-1", "i-1", &liquid)
        .await
        .unwrap();
    cancel(&client, &signs, "codex", "flow-1", &liquid)
        .await
        .unwrap();
    assert_eq!(
        fake.payloads("provider.auth.respond"),
        [
            json!({"instanceId": "codex", "flowId": "flow-1", "interactionId": "i-1",
            "response": {"type": "browser", "action": "accept"}})
        ]
    );
    assert_eq!(
        fake.payloads("provider.auth.cancel"),
        [json!({"instanceId": "codex", "flowId": "flow-1"})]
    );
    assert!(fake.payloads("provider.auth.start").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_provider_shows_the_half_of_its_setup_that_t3_offers() {
    let fake = Fake::start(|tag, _, id| match tag {
        AUTH => vec![chunk(id, vec![auth("idle", Value::Null)])],
        _ => vec![fail(id, refusal("not available"))],
    })
    .await;
    let signs = SignIns::default();
    let setup = follow(&fake.client().await, &signs, "cursor", &here("liquid"))
        .await
        .unwrap();
    let ProviderSetup { install, sign_in } = setup.current();
    assert!(install.is_none() && sign_in.is_some());
    let neither = Fake::start(|_, _, id| vec![fail(id, refusal("not available"))]).await;
    let refused = follow(&neither.client().await, &signs, "pi", &here("liquid")).await;
    assert_eq!(refused.err().as_deref(), Some("not available"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_provider_that_t3_rebuilds_is_waited_for_and_its_old_setup_ends() {
    const GONE: &str = "This provider instance is no longer available.";
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let fake = Fake::start(move |tag, _, id| match tag {
        AUTH if asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 => {
            vec![fail(id, refusal(GONE))]
        }
        AUTH => vec![chunk(id, vec![auth("idle", Value::Null)])],
        _ => vec![chunk(id, vec![idle_install()])],
    })
    .await;
    let signs = SignIns::default();
    let client = fake.client().await;
    let mut setup = follow(&client, &signs, "codex", &here("liquid"))
        .await
        .unwrap();
    assert!(setup.current().sign_in.is_some());
    fake.end(AUTH, refusal(GONE));
    assert_eq!(within("the end", setup.changed()).await, None);
}
