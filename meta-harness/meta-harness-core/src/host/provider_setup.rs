use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Host, each, text};
use crate::Secret;
use crate::t3::{Client, Failure, Subscription, Watch};
use crate::util::lock;

const ELSEWHERE: &str = "Sign-in is in progress in another client.";
const REBUILT: &str = "This provider instance is no longer available.";
const REBUILD_TRIES: usize = 8;
const REBUILD_PAUSE: Duration = Duration::from_millis(250);

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InstallPhase {
    #[default]
    Idle,
    Downloading,
    Extracting,
    Verifying,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProviderInstall {
    pub phase: InstallPhase,
    pub operation: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub message: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SignInPhase {
    #[default]
    Idle,
    Starting,
    Waiting,
    Verifying,
    Succeeded,
    Failed,
    Cancelled,
}

impl SignInPhase {
    pub fn active(self) -> bool {
        matches!(self, Self::Starting | Self::Waiting | Self::Verifying)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SignInMethod {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SignInStep {
    Browser {
        id: String,
        url: Secret,
        consent: bool,
    },
    DeviceCode {
        url: Secret,
        code: Secret,
    },
    Typed,
    UnsafeLink,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProviderSignIn {
    pub phase: SignInPhase,
    pub flow: Option<String>,
    pub message: Option<String>,
    pub methods: Vec<SignInMethod>,
    pub step: Option<SignInStep>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderSetup {
    pub install: Option<ProviderInstall>,
    pub sign_in: Option<ProviderSignIn>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupClient {
    pub name: String,
    pub same_machine: bool,
}

#[derive(Default)]
pub(crate) struct SignIns {
    owners: Arc<Mutex<HashMap<String, SetupClient>>>,
    starting: tokio::sync::Mutex<()>,
}

impl SignIns {
    pub(crate) fn claim(&self, instance: &str, client: &SetupClient) {
        lock(&self.owners).insert(instance.to_owned(), client.clone());
    }

    fn check(&self, instance: &str, client: &SetupClient) -> Result<(), String> {
        if lock(&self.owners).get(instance) == Some(client) {
            return Ok(());
        }
        Err(ELSEWHERE.to_owned())
    }
}

impl Host {
    pub async fn provider_setup(
        &self,
        instance: &str,
        client: &SetupClient,
    ) -> Result<Watch<ProviderSetup>, String> {
        follow(&self.client, &self.sign_ins, instance, client).await
    }

    pub async fn install_provider(&self, instance: &str) -> Result<(), String> {
        install(&self.client, instance).await
    }

    pub async fn cancel_install(&self, instance: &str, operation: &str) -> Result<(), String> {
        cancel_install(&self.client, instance, operation).await
    }

    pub async fn start_sign_in(
        &self,
        instance: &str,
        method: Option<&str>,
        client: &SetupClient,
    ) -> Result<(), String> {
        start(&self.client, &self.sign_ins, instance, method, client).await
    }

    pub async fn accept_sign_in(
        &self,
        instance: &str,
        flow: &str,
        step: &str,
        client: &SetupClient,
    ) -> Result<(), String> {
        accept(&self.client, &self.sign_ins, instance, flow, step, client).await
    }

    pub async fn cancel_sign_in(
        &self,
        instance: &str,
        flow: &str,
        client: &SetupClient,
    ) -> Result<(), String> {
        cancel(&self.client, &self.sign_ins, instance, flow, client).await
    }
}

pub(crate) async fn install(client: &Client, instance: &str) -> Result<(), String> {
    let call = client.call("provider.install.start", json!({"instanceId": instance}));
    call.await.map(|_| ())
}

pub(crate) async fn cancel_install(
    client: &Client,
    instance: &str,
    operation: &str,
) -> Result<(), String> {
    client
        .call(
            "provider.install.cancel",
            json!({"instanceId": instance, "operationId": operation}),
        )
        .await
        .map(|_| ())
}

pub(crate) async fn start(
    t3: &Client,
    signs: &SignIns,
    instance: &str,
    method: Option<&str>,
    client: &SetupClient,
) -> Result<(), String> {
    let _start = signs.starting.lock().await;
    let (state, _) = opened(t3, "provider.auth.subscribe", instance)
        .await
        .map_err(why)?;
    let current = sign_in_of(&state, client.same_machine);
    if current.phase.active() {
        signs.check(instance, client)?;
    }
    let mut wanted = json!({
        "instanceId": instance,
        "callbackMode": if client.same_machine { "server" } else { "client" },
    });
    if let Some(method) = method {
        if !current.methods.iter().any(|known| known.id == method) {
            return Err(
                "This way to sign in needs something typed. Sign in on the agent host \
                        with the provider's own command."
                    .to_owned(),
            );
        }
        wanted["methodId"] = json!(method);
    }
    signs.claim(instance, client);
    t3.call("provider.auth.start", wanted).await.map(|_| ())
}

pub(crate) async fn accept(
    t3: &Client,
    signs: &SignIns,
    instance: &str,
    flow: &str,
    step: &str,
    client: &SetupClient,
) -> Result<(), String> {
    signs.check(instance, client)?;
    t3.call(
        "provider.auth.respond",
        json!({"instanceId": instance, "flowId": flow, "interactionId": step,
            "response": {"type": "browser", "action": "accept"}}),
    )
    .await
    .map(|_| ())
}

pub(crate) async fn cancel(
    t3: &Client,
    signs: &SignIns,
    instance: &str,
    flow: &str,
    client: &SetupClient,
) -> Result<(), String> {
    signs.check(instance, client)?;
    t3.call(
        "provider.auth.cancel",
        json!({"instanceId": instance, "flowId": flow}),
    )
    .await
    .map(|_| ())
}

async fn opened(t3: &Client, tag: &str, instance: &str) -> Result<(Value, Subscription), Failure> {
    let mut stream = t3
        .stream(tag, json!({"instanceId": instance}))
        .await
        .map_err(|_| Failure::ConnectionLost)?;
    match stream.recv().await {
        Some(first) => Ok((first, stream)),
        None => Err(stream.failure().unwrap_or(Failure::ConnectionLost)),
    }
}

fn why(failure: Failure) -> String {
    match failure {
        Failure::Refused(why) => why,
        Failure::ConnectionLost => "T3 ended the provider's setup status.".to_owned(),
    }
}

async fn next(stream: &mut Option<Subscription>) -> Option<Value> {
    match stream {
        Some(open) => open.recv().await,
        None => std::future::pending().await,
    }
}

fn rebuilding<T>(half: &Result<T, Failure>) -> bool {
    matches!(half, Err(Failure::Refused(why)) if why == REBUILT)
}

pub(crate) async fn follow(
    t3: &Client,
    signs: &SignIns,
    instance: &str,
    client: &SetupClient,
) -> Result<Watch<ProviderSetup>, String> {
    let mut tries = 1;
    let (installs, auths) = loop {
        let halves = tokio::join!(
            opened(t3, "provider.install.subscribe", instance),
            opened(t3, "provider.auth.subscribe", instance),
        );
        if tries == REBUILD_TRIES || !(rebuilding(&halves.0) || rebuilding(&halves.1)) {
            break halves;
        }
        tries += 1;
        tokio::time::sleep(REBUILD_PAUSE).await;
    };
    let (installs, auths) = match (installs, auths) {
        (Err(Failure::Refused(_)), Err(failure))
        | (Err(failure @ Failure::ConnectionLost), _)
        | (_, Err(failure @ Failure::ConnectionLost)) => return Err(why(failure)),
        (installs, auths) => (installs.ok(), auths.ok()),
    };
    let (instance, client) = (instance.to_owned(), client.clone());
    let owners = signs.owners.clone();
    let shown = move |state: &Value| {
        let sign_in = sign_in_of(state, client.same_machine);
        if sign_in.phase.active() && lock(&owners).get(&instance) != Some(&client) {
            return ProviderSignIn {
                flow: None,
                step: None,
                message: Some(ELSEWHERE.to_owned()),
                ..sign_in
            };
        }
        sign_in
    };
    let (state, mut installs) = installs.unzip();
    let install = state.as_ref().map(install_of);
    let (state, mut auths) = auths.unzip();
    let sign_in = state.as_ref().map(&shown);
    let mut setup = ProviderSetup { install, sign_in };
    let (sender, latest) = tokio::sync::watch::channel(setup.clone());
    let task = tokio::spawn(async move {
        loop {
            let told = tokio::select! {
                state = next(&mut installs) => {
                    state.map(|state| setup.install = Some(install_of(&state)))
                }
                state = next(&mut auths) => {
                    state.map(|state| setup.sign_in = Some(shown(&state)))
                }
            };
            if told.is_none() || sender.send(setup.clone()).is_err() {
                break;
            }
        }
    });
    Ok(Watch::of(latest, task))
}

fn filled(value: &Value) -> Option<String> {
    let text = value.as_str().map(str::trim);
    text.filter(|text| !text.is_empty()).map(str::to_owned)
}

fn install_of(state: &Value) -> ProviderInstall {
    ProviderInstall {
        phase: serde_json::from_value(state["phase"].clone()).unwrap_or_default(),
        operation: filled(&state["operationId"]),
        downloaded_bytes: state["downloadedBytes"].as_u64().unwrap_or_default(),
        total_bytes: state["totalBytes"].as_u64(),
        message: filled(&state["message"]),
    }
}

fn sign_in_of(state: &Value, same_machine: bool) -> ProviderSignIn {
    let phase: SignInPhase = serde_json::from_value(state["phase"].clone()).unwrap_or_default();
    ProviderSignIn {
        phase,
        flow: filled(&state["flowId"]),
        message: filled(&state["message"]),
        methods: each(&state["methods"])
            .filter(|method| method["type"] == "agent")
            .map(|method| SignInMethod {
                id: text(&method["id"]),
                name: text(&method["name"]),
                description: filled(&method["description"]),
            })
            .collect(),
        step: (phase == SignInPhase::Waiting)
            .then(|| step_of(state, same_machine))
            .flatten(),
    }
}

fn step_of(state: &Value, same_machine: bool) -> Option<SignInStep> {
    let interaction = &state["interaction"];
    let bare = interaction.is_null();
    let pasted = bare || interaction["acceptsCallback"] == true;
    let url = match interaction["type"].as_str() {
        Some("browser") if pasted && interaction["callbackKind"] == "code" => {
            return Some(SignInStep::Typed);
        }
        Some("browser" | "deviceCode") => &interaction["url"],
        None if bare => &state["authorizationUrl"],
        _ => return Some(SignInStep::Typed),
    };
    let url = url.as_str()?;
    if !opens_safely(url) {
        return Some(SignInStep::UnsafeLink);
    }
    let url = Secret::from(url.to_owned());
    if interaction["type"] == "deviceCode" {
        return Some(SignInStep::DeviceCode {
            url,
            code: text(&interaction["userCode"]).into(),
        });
    }
    if pasted && !same_machine {
        return Some(SignInStep::Typed);
    }
    Some(SignInStep::Browser {
        id: text(&interaction["id"]),
        url,
        consent: interaction["requiresConsent"] == true,
    })
}

fn opens_safely(address: &str) -> bool {
    !address.contains(char::is_whitespace)
        && Url::parse(address).is_ok_and(|url| {
            url.scheme() == "https"
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
        })
}
