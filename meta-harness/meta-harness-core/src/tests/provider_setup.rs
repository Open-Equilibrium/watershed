use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, fail, ok};
use super::{until, within};
use crate::Secret;
use crate::api::HostCall;
use crate::host::provider_setup::{
    InstallPhase, PastedBack, ProviderSetup, SetupClient, SignInCode, SignInPhase, SignInStep,
    SignIns, accept, cancel, cancel_install, finish, follow, install, replace, sign_out, start,
};
use crate::t3::SHELL;

const INSTALL: &str = "provider.install.subscribe";
const AUTH: &str = "provider.auth.subscribe";
const GONE: &str = "This provider instance is no longer available.";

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

fn refusal(instance: &str, why: &str) -> Value {
    json!([{"_tag": "Fail", "error": {"_tag": "ProviderSetupError", "instanceId": instance,
        "operation": "subscribe", "detail": why}}])
}

fn auth(phase: &str, interaction: Value) -> Value {
    auth_of("codex", phase, interaction)
}

fn auth_of(instance: &str, phase: &str, interaction: Value) -> Value {
    json!({"instanceId": instance, "phase": phase, "flowId": "flow-1", "authorizationUrl": null,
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

fn no_threads() -> Value {
    json!({"snapshot": {"projects": [], "threads": []}})
}

async fn host_showing(state: Value) -> Fake {
    Fake::start(move |tag, _, id| match tag {
        INSTALL => vec![chunk(id, vec![idle_install()])],
        AUTH => vec![chunk(id, vec![state.clone()])],
        SHELL => vec![chunk(id, vec![no_threads()])],
        "provider.auth.start" => vec![ok(id, state.clone())],
        _ => vec![ok(id, json!({}))],
    })
    .await
}

async fn rebuilt_after(refusals: usize) -> Fake {
    let asked = AtomicUsize::new(0);
    Fake::start(move |tag, _, id| match tag {
        AUTH if asked.fetch_add(1, Ordering::SeqCst) < refusals => {
            vec![fail(id, refusal("codex", GONE))]
        }
        AUTH => vec![chunk(id, vec![auth("idle", Value::Null)])],
        _ => vec![chunk(id, vec![idle_install()])],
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
    let Some(SignInStep::Browser {
        id,
        url,
        consent,
        paste: None,
    }) = &shown
    else {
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

fn pasted(text: &str) -> Secret {
    Secret::from(text.to_owned())
}

fn code(flow: &str, step: &str, asked: PastedBack, text: &str) -> SignInCode {
    SignInCode {
        flow: flow.to_owned(),
        step: step.to_owned(),
        asked,
        pasted: pasted(text),
    }
}

fn code_login() -> Value {
    let fields = json!([{"name": "code", "label": "Code from the page", "secret": false}]);
    let mut state = auth(
        "waiting",
        json!({"type": "credentials", "id": "i-1", "fields": fields}),
    );
    state["authorizationUrl"] = json!("https://accounts.google.com/o/oauth2/auth");
    state
}

#[tokio::test(flavor = "multi_thread")]
async fn a_code_or_address_the_browser_shows_is_passed_once_to_the_waiting_sign_in() {
    let page = "https://claude.ai/oauth/authorize";
    let accepts = |kind: Value| {
        let extra = json!({"acceptsCallback": true, "callbackKind": kind});
        auth("waiting", browser(page, extra))
    };
    let mut bare = auth("waiting", Value::Null);
    bare["authorizationUrl"] = json!(page);
    let complete = "provider.auth.complete";
    for (state, client, kind, call) in [
        (
            accepts(json!("code")),
            here("liquid"),
            PastedBack::Code,
            complete,
        ),
        (
            accepts(json!("url")),
            away("ipad"),
            PastedBack::Address,
            complete,
        ),
        (
            accepts(Value::Null),
            here("liquid"),
            PastedBack::Address,
            complete,
        ),
        (bare, away("ipad"), PastedBack::Address, complete),
        (
            code_login(),
            away("ipad"),
            PastedBack::Code,
            "provider.auth.respond",
        ),
    ] {
        let fake = host_showing(state.clone()).await;
        let t3 = fake.client().await;
        let signs = SignIns::default();
        signs.claim("codex", &client);
        let setup = follow(&t3, &signs, "codex", &client).await.unwrap();
        let shown = setup.current().sign_in.unwrap().step;
        assert!(
            matches!(shown, Some(SignInStep::Browser { paste: Some(p), .. }) if p == kind),
            "{state}: {shown:?}"
        );
        let Some(SignInStep::Browser { id, .. }) = shown else {
            unreachable!();
        };
        let other = match kind {
            PastedBack::Code => PastedBack::Address,
            PastedBack::Address => PastedBack::Code,
        };
        for refused in [
            code("flow-1", &id, kind, " "),
            code("flow-1", &id, kind, "a\nb"),
            code("flow-0", &id, kind, "one-time"),
            code("flow-1", "i-0", kind, "one-time"),
            code("flow-1", &id, other, "one-time"),
        ] {
            let refused = finish(&t3, &signs, "codex", &refused, &client).await;
            refused.unwrap_err();
        }
        let asked = code("flow-1", &id, kind, " one-time\n");
        finish(&t3, &signs, "codex", &asked, &client).await.unwrap();
        let sent = if call == complete {
            json!({"instanceId": "codex", "flowId": "flow-1", "callbackUrl": "one-time"})
        } else {
            json!({"instanceId": "codex", "flowId": "flow-1", "interactionId": "i-1",
                "response": {"type": "credentials", "values": {"code": "one-time"}}})
        };
        let mut calls = fake.payloads(complete);
        calls.extend(fake.payloads("provider.auth.respond"));
        assert_eq!(calls, [sent]);
        assert_eq!(fake.payloads(call).len(), 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_password_a_key_and_a_terminal_have_no_field() {
    let field = |name: &str, secret: bool| json!({"name": name, "label": "It", "secret": secret});
    let asks = |fields: Value| {
        let mut state = code_login();
        state["interaction"]["fields"] = fields;
        state
    };
    let mut without_page = code_login();
    without_page["authorizationUrl"] = Value::Null;
    let terminal = json!({"type": "terminal", "id": "i-1", "output": "Password:"});
    let client = here("liquid");
    for state in [
        asks(json!([field("apiKey", true)])),
        asks(json!([field("code", true)])),
        asks(json!([field("password", false)])),
        asks(json!([field("code", false), field("password", false)])),
        asks(json!([])),
        without_page,
        auth("waiting", terminal),
        auth("waiting", browser("https://auth.example/", json!({}))),
    ] {
        let fake = host_showing(state.clone()).await;
        let t3 = fake.client().await;
        let signs = SignIns::default();
        signs.claim("codex", &client);
        if state["interaction"]["type"] != "browser" {
            let setup = follow(&t3, &signs, "codex", &client).await.unwrap();
            let shown = setup.current().sign_in.unwrap().step;
            assert_eq!(shown, Some(SignInStep::Typed), "{state}");
        }
        let asked = code("flow-1", "i-1", PastedBack::Code, "one-time");
        let refused = finish(&t3, &signs, "codex", &asked, &client).await;
        refused.unwrap_err();
        for call in ["provider.auth.complete", "provider.auth.respond"] {
            assert!(fake.payloads(call).is_empty(), "{state}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pasted_code_shows_in_no_error_and_no_debug_output() {
    let extra = json!({"acceptsCallback": true, "callbackKind": "code"});
    let state = auth("waiting", browser("https://claude.ai/oauth", extra));
    let answers = |detail: &'static str| {
        let state = state.clone();
        Fake::start(move |tag, _, id| match tag {
            AUTH => vec![chunk(id, vec![state.clone()])],
            _ => vec![fail(id, refusal("codex", detail))],
        })
    };
    let client = here("liquid");
    let signs = SignIns::default();
    signs.claim("codex", &client);
    let hash = "fake-one-time#fake-state";
    let slash = "4/fake-AbC+d%2fE";
    for (text, detail, shown) in [
        (hash, "Could not read fake-one-time#fake-state.", None),
        (hash, "invalid_grant fake-one-time", None),
        (
            slash,
            "token request failed: code=4%2Ffake-AbC%2Bd%2FE&x=1",
            None,
        ),
        (
            slash,
            "token request failed: code=4%252Ffake-AbC%252Bd%252FE",
            None,
        ),
        (slash, "token request failed: \"4\\/fake-AbC+d/E\"", None),
        (
            slash,
            "token request failed: 100%25252525252541 of 4/other",
            Some("was not accepted"),
        ),
        (
            "fake-%2525252525253d",
            "Another code was sent.",
            Some("was not accepted"),
        ),
        ("fake-#s", "invalid_grant fake-", None),
        (
            "http://localhost/callback?state=s&code=fake-",
            "invalid_grant fake-",
            None,
        ),
        (
            hash,
            "A code was already sent, 100%.",
            Some("already sent, 100%"),
        ),
    ] {
        let one_time = code("flow-1", "i-1", PastedBack::Code, text);
        let fake = answers(detail).await;
        let t3 = fake.client().await;
        let refused = finish(&t3, &signs, "codex", &one_time, &client).await;
        let error = refused.unwrap_err();
        let sent = fake.payloads("provider.auth.complete");
        assert_eq!(sent.len(), 1, "{detail}");
        assert_eq!(sent[0]["callbackUrl"], text);
        assert!(!error.contains("fake-"), "{error}");
        assert!(shown.is_none_or(|shown| error.contains(shown)), "{error}");
    }
    let call = HostCall::FinishSignIn {
        instance: "codex".to_owned(),
        code: code("flow-1", "i-1", PastedBack::Code, "fake-one-time"),
    };
    assert!(!format!("{call:?}").contains("fake-"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_page_opens_over_https_only() {
    for url in [
        "http://auth.example/authorize",
        "https://",
        "https://user:pass@auth.example/",
        "https://auth.example/a b",
        "https://auth.example\\@evil.example/",
        "https://auth.example/\u{202e}evil",
        "https://auth.example/?next=\u{2066}evil",
        "https://auth\u{200b}.example/",
        "https://auth.example/\u{7}",
    ] {
        let shown = step(auth("waiting", browser(url, json!({}))), &here("liquid")).await;
        assert_eq!(shown, Some(SignInStep::UnsafeLink), "{url:?}");
    }
    let written = browser("HTTPS://Auth.Exämple/päth", json!({}));
    let shown = step(auth("waiting", written), &here("liquid")).await;
    let Some(SignInStep::Browser { url, .. }) = shown else {
        panic!("{shown:?}");
    };
    assert_eq!(&*url, "https://auth.xn--exmple-cua/p%C3%A4th");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_way_to_sign_in_with_a_password_or_key_is_not_offered() {
    let fake = host_showing(auth("idle", Value::Null)).await;
    let client = fake.client().await;
    let (signs, liquid) = (SignIns::default(), here("liquid"));
    let setup = follow(&client, &signs, "codex", &liquid).await.unwrap();
    let methods = setup.current().sign_in.unwrap().methods;
    assert_eq!(methods.len(), 1);
    assert_eq!((&*methods[0].id, &*methods[0].name), ("chatgpt", "ChatGPT"));
    let refused = start(&client, &signs, "codex", Some("apiKey"), &liquid).await;
    assert!(refused.unwrap_err().contains("password or key"));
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
async fn a_code_from_another_client_reaches_no_sign_in() {
    let accepts = json!({"acceptsCallback": true, "callbackKind": "code"});
    let page = auth("waiting", browser("https://claude.ai/oauth", accepts));
    for state in [page, code_login()] {
        let fake = host_showing(state).await;
        let client = fake.client().await;
        let signs = SignIns::default();
        signs.claim("codex", &here("liquid"));
        let asked = code("flow-1", "i-1", PastedBack::Code, "one-time");
        for other in [here("other"), away("liquid")] {
            let refused = finish(&client, &signs, "codex", &asked, &other).await;
            assert!(refused.unwrap_err().contains("another client"));
        }
        for call in ["provider.auth.complete", "provider.auth.respond"] {
            assert!(fake.payloads(call).is_empty());
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_provider_shows_the_half_of_its_setup_that_t3_offers() {
    let fake = Fake::start(|tag, _, id| match tag {
        AUTH => vec![chunk(id, vec![auth_of("cursor", "idle", Value::Null)])],
        _ => vec![fail(id, refusal("cursor", "not available"))],
    })
    .await;
    let signs = SignIns::default();
    let setup = follow(&fake.client().await, &signs, "cursor", &here("liquid"))
        .await
        .unwrap();
    let ProviderSetup { install, sign_in } = setup.current();
    assert!(install.is_none() && sign_in.is_some());
    let neither = Fake::start(|_, _, id| vec![fail(id, refusal("pi", "not available"))]).await;
    let refused = follow(&neither.client().await, &signs, "pi", &here("liquid")).await;
    assert_eq!(refused.err().as_deref(), Some("not available"));
    for (fake, instance) in [(fake, "cursor"), (neither, "pi")] {
        for tag in [INSTALL, AUTH] {
            assert_eq!(fake.payloads(tag), [json!({"instanceId": instance})]);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_provider_that_t3_rebuilds_is_waited_for_and_its_old_setup_ends() {
    let fake = rebuilt_after(1).await;
    let signs = SignIns::default();
    let client = fake.client().await;
    let mut setup = follow(&client, &signs, "codex", &here("liquid"))
        .await
        .unwrap();
    assert!(setup.current().sign_in.is_some());
    fake.answer(fail(&fake.request_id(AUTH), refusal("codex", GONE)));
    assert_eq!(within("the end", setup.changed()).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_half_that_t3_rebuilds_for_long_joins_the_open_setup() {
    let fake = rebuilt_after(10).await;
    let signs = SignIns::default();
    let mut setup = follow(&fake.client().await, &signs, "codex", &here("liquid"))
        .await
        .unwrap();
    let first = setup.current();
    assert!(first.install.is_some() && first.sign_in.is_none());
    let mut running = idle_install();
    running["phase"] = json!("downloading");
    fake.push(INSTALL, vec![running]);
    let shown = within("the progress", setup.changed()).await.unwrap();
    assert_eq!(shown.install.unwrap().phase, InstallPhase::Downloading);
    let shown = within("the sign-in", setup.changed()).await.unwrap();
    assert_eq!(shown.sign_in.unwrap().phase, SignInPhase::Idle);
    assert_eq!(shown.install.unwrap().phase, InstallPhase::Downloading);
    fake.push(AUTH, vec![auth("starting", Value::Null)]);
    let shown = within("the next step", setup.changed()).await.unwrap();
    assert_eq!(shown.sign_in.unwrap().phase, SignInPhase::Starting);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_started_sign_in_belongs_to_the_client_that_started_it() {
    let started = Arc::new(AtomicBool::new(false));
    let now = started.clone();
    let page = "https://auth.openai.com/authorize";
    let fake = Fake::start(move |tag, _, id| {
        let waiting = auth("waiting", browser(page, json!({"requiresConsent": true})));
        match tag {
            "provider.auth.start" => {
                now.store(true, Ordering::SeqCst);
                vec![ok(id, waiting)]
            }
            AUTH if now.load(Ordering::SeqCst) => vec![chunk(id, vec![waiting])],
            AUTH => vec![chunk(id, vec![auth("idle", Value::Null)])],
            INSTALL => vec![chunk(id, vec![idle_install()])],
            _ => vec![ok(id, json!({}))],
        }
    })
    .await;
    let client = fake.client().await;
    let (signs, liquid, other) = (SignIns::default(), here("liquid"), here("other"));
    let sign_in = async |who: &SetupClient| {
        let setup = follow(&client, &signs, "codex", who).await.unwrap();
        setup.current().sign_in.unwrap()
    };
    assert_eq!(sign_in(&liquid).await.phase, SignInPhase::Idle);
    start(&client, &signs, "codex", None, &liquid)
        .await
        .unwrap();
    assert!(started.load(Ordering::SeqCst));
    let shown = sign_in(&liquid).await;
    assert_eq!(shown.flow.as_deref(), Some("flow-1"));
    assert!(matches!(shown.step, Some(SignInStep::Browser { .. })));
    assert_eq!(sign_in(&other).await.step, None);
    let refused = accept(&client, &signs, "codex", "flow-1", "i-1", &other).await;
    assert!(refused.unwrap_err().contains("another client"));
    accept(&client, &signs, "codex", "flow-1", "i-1", &liquid)
        .await
        .unwrap();
    cancel(&client, &signs, "codex", "flow-1", &liquid)
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_out_waits_for_the_sign_in_of_another_client() {
    let fake = host_showing(auth("waiting", Value::Null)).await;
    let client = fake.client().await;
    let (signs, liquid) = (SignIns::default(), here("liquid"));
    signs.claim("codex", &liquid);
    let refused = sign_out(&client, &signs, "codex", &here("other")).await;
    assert!(refused.unwrap_err().contains("another client"));
    assert!(fake.payloads("provider.auth.logout").is_empty());
    sign_out(&client, &signs, "codex", &liquid).await.unwrap();
    let idle = host_showing(auth("idle", Value::Null)).await;
    sign_out(&idle.client().await, &signs, "codex", &away("ipad"))
        .await
        .unwrap();
    for fake in [fake, idle] {
        assert_eq!(
            fake.payloads("provider.auth.logout"),
            [json!({"instanceId": "codex"})]
        );
    }
}

fn loading() -> Value {
    json!({"instanceId": "codex", "phase": "idle"})
}

#[tokio::test(flavor = "multi_thread")]
async fn a_home_is_not_replaced_when_a_sign_in_starts_while_its_ways_to_sign_in_load() {
    let fake = host_showing(loading()).await;
    let (t3, signs) = (fake.client().await, SignIns::default());
    let saved = AtomicBool::new(false);
    let save = async {
        saved.store(true, Ordering::SeqCst);
        Ok(())
    };
    let begun = async {
        until("the sign-in is read".to_owned(), || {
            !fake.payloads(AUTH).is_empty()
        })
        .await;
        fake.push(AUTH, vec![auth("starting", Value::Null)]);
    };
    let (replaced, ()) = within("the refusal", async {
        tokio::join!(replace(&t3, &signs, "codex", None, save), begun)
    })
    .await;
    let why = replaced.unwrap_err();
    assert!(why.contains("sign-in of codex is running"), "{why}");
    assert!(!saved.load(Ordering::SeqCst));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_starts_only_after_the_home_that_is_being_replaced() {
    let fake = host_showing(auth("idle", Value::Null)).await;
    let (t3, signs) = (fake.client().await, SignIns::default());
    let started = || fake.payloads("provider.auth.start").len();
    let save = async {
        until("the sign-in is read".to_owned(), || {
            !fake.payloads(AUTH).is_empty()
        })
        .await;
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert_eq!(started(), 0, "the home is not replaced yet");
        fake.push(AUTH, vec![auth("idle", Value::Null)]);
        Ok(())
    };
    let client = here("Liquid");
    let (replaced, begun) = within("both", async {
        tokio::join!(
            replace(&t3, &signs, "codex", None, save),
            start(&t3, &signs, "codex", None, &client),
        )
    })
    .await;
    assert_eq!((replaced, begun), (Ok(true), Ok(())));
    assert_eq!(started(), 1);
}
