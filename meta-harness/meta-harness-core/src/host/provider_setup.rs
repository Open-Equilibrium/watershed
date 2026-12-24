use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::provider_instances::provider_of;
use super::{Host, each, text};
use crate::Secret;
use crate::t3::{Client, Failure, Subscription, Watch};
use crate::util::lock;
use crate::visible_name;

const INSTALL: &str = "provider.install.subscribe";
const AUTH: &str = "provider.auth.subscribe";
const PROVIDERS: &str = "subscribeServerConfig";
const ELSEWHERE: &str = "Sign-in is in progress in another client.";
const REBUILT: &str = "This provider instance is no longer available.";
const REBUILD_TRIES: usize = 8;
const REBUILD_PAUSE: Duration = Duration::from_millis(250);
const LONG_REBUILD_PAUSE: Duration = Duration::from_secs(1);
const REPLACED_WAIT: Duration = Duration::from_secs(10);
const CODE_FIELD: &str = "code";
const PASTED_LENGTH: usize = 16_384;

const DECODING_ROUNDS: usize = 4;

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

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PastedBack {
    Code,
    Address,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SignInCode {
    pub flow: String,
    pub step: String,
    pub asked: PastedBack,
    pub pasted: Secret,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SignInStep {
    Browser {
        id: String,
        url: Secret,
        consent: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paste: Option<PastedBack>,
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

    pub async fn finish_sign_in(
        &self,
        instance: &str,
        code: &SignInCode,
        client: &SetupClient,
    ) -> Result<(), String> {
        finish(&self.client, &self.sign_ins, instance, code, client).await
    }

    pub async fn cancel_sign_in(
        &self,
        instance: &str,
        flow: &str,
        client: &SetupClient,
    ) -> Result<(), String> {
        cancel(&self.client, &self.sign_ins, instance, flow, client).await
    }

    pub async fn sign_out(&self, instance: &str, client: &SetupClient) -> Result<(), String> {
        sign_out(&self.client, &self.sign_ins, instance, client).await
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
    let (state, _) = opened(t3, AUTH, instance).await.map_err(why)?;
    let current = sign_in_of(&state);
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
                "This way to sign in asks for a password or key. Sign in on the agent host \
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

pub(crate) async fn finish(
    t3: &Client,
    signs: &SignIns,
    instance: &str,
    code: &SignInCode,
    client: &SetupClient,
) -> Result<(), String> {
    signs.check(instance, client)?;
    let flow = &code.flow;
    let pasted = pasted_back(&code.pasted)?;
    let (state, _) = opened(t3, AUTH, instance).await.map_err(why)?;
    let current = sign_in_of(&state);
    let Some(SignInStep::Browser {
        id,
        paste: Some(asked),
        ..
    }) = current.step
    else {
        return Err("This sign-in waits for nothing pasted.".to_owned());
    };
    if current.flow.as_ref() != Some(flow) {
        return Err("This sign-in has ended. Start it again.".to_owned());
    }
    if (&id, asked) != (&code.step, code.asked) {
        return Err("This sign-in now asks for something else. Look at its page again.".to_owned());
    }
    let interaction = &state["interaction"];
    let (call, payload) = if interaction["type"] == "credentials" {
        let response = json!({"type": "credentials", "values": {CODE_FIELD: pasted}});
        (
            "provider.auth.respond",
            json!({"instanceId": instance, "flowId": flow, "interactionId": interaction["id"],
                "response": response}),
        )
    } else {
        (
            "provider.auth.complete",
            json!({"instanceId": instance, "flowId": flow, "callbackUrl": pasted}),
        )
    };
    let sent = t3.call(call, payload).await;
    sent.map(|_| ()).map_err(|error| unsaid(error, pasted))
}

pub(crate) fn pasted_back(pasted: &Secret) -> Result<&str, String> {
    let pasted = pasted.trim();
    if pasted.is_empty() || pasted.len() > PASTED_LENGTH || pasted.contains(char::is_control) {
        return Err("Paste the code or the address from your browser.".to_owned());
    }
    Ok(pasted)
}

pub(crate) fn unsaid(error: String, pasted: &str) -> String {
    let said = plain(&error);
    let written = pasted.split(['?', '&', '#', '=']).map(str::to_owned);
    let address = Url::parse(pasted).ok();
    let read = address.iter().flat_map(|address| address.query_pairs());
    let code = read
        .clone()
        .find_map(|(name, value)| (name == CODE_FIELD).then(|| value.into_owned()));
    let parts = written
        .chain(read.map(|(_, value)| value.into_owned()))
        .filter(|part| part.len() > 5);
    let whole = pasted.split('#').take(1).chain([pasted]).map(str::to_owned);
    let mut parts = parts.chain(code).chain(whole);
    let told = |part: &str| match (&said, plain(part)) {
        (Some(said), Some(part)) => said.contains(&part),
        _ => true,
    };
    if parts.any(|part| !part.is_empty() && told(&part)) {
        return "What you pasted was not accepted. Start the sign-in again.".to_owned();
    }
    error
}

fn plain(text: &str) -> Option<String> {
    let mut plain = text.replace('\\', "");
    for _ in 0..DECODING_ROUNDS {
        let decoded = percent_decoded(&plain);
        if decoded == plain {
            return Some(plain.replace('+', " "));
        }
        plain = decoded;
    }
    None
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut decoded, mut at) = (Vec::with_capacity(bytes.len()), 0);
    while at < bytes.len() {
        let hex = |place: usize| (*bytes.get(place)? as char).to_digit(16);
        let pair = hex(at + 1).zip(hex(at + 2));
        if let (b'%', Some((high, low))) = (bytes[at], pair) {
            decoded.push((high * 16 + low) as u8);
            at += 3;
        } else {
            decoded.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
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

pub(crate) async fn sign_out(
    t3: &Client,
    signs: &SignIns,
    instance: &str,
    client: &SetupClient,
) -> Result<(), String> {
    let _start = signs.starting.lock().await;
    let (state, _) = opened(t3, AUTH, instance).await.map_err(why)?;
    if sign_in_of(&state).phase.active() {
        signs.check(instance, client)?;
    }
    t3.call("provider.auth.logout", json!({"instanceId": instance}))
        .await
        .map(|_| ())
}

pub(crate) async fn replace(
    t3: &Client,
    signs: &SignIns,
    instance: &str,
    new_home: Option<&Path>,
    save: impl Future<Output = Result<(), String>>,
) -> Result<bool, String> {
    let _start = signs.starting.lock().await;
    let Some(_moving) = t3.moving(instance).await? else {
        return Ok(false);
    };
    let until = Instant::now() + REPLACED_WAIT;
    let mut listed = None;
    if let Some(home) = new_home {
        let home = real(home);
        let mut providers = t3.stream(PROVIDERS, json!({})).await?;
        let before = until_listed(&mut providers, instance, until, |at| {
            at != &Some(Some(home.clone()))
        })
        .await;
        listed = (before != Some(None)).then_some((providers, home));
    }
    let mut running = match opened(t3, AUTH, instance).await {
        Ok((state, mut stream)) => {
            if signing_in(&state) || (!offers(&state) && offered(&mut stream, until).await) {
                return Err(format!(
                    "The sign-in of {instance} is running, so its home is set up after it."
                ));
            }
            Some(stream)
        }
        Err(Failure::Refused(..)) => None,
        Err(lost) => return Err(why(lost)),
    };
    save.await?;
    if let Some((providers, home)) = &mut listed {
        let moved = |at: &Listed| {
            at.as_ref()
                .is_some_and(|at| at.as_ref().is_none_or(|at| at == home))
        };
        until_listed(providers, instance, until, moved).await;
    } else if let Some(stream) = &mut running {
        offered(stream, until).await;
    }
    Ok(true)
}

type Listed = Option<Option<PathBuf>>;

async fn until_listed(
    providers: &mut Subscription,
    instance: &str,
    until: Instant,
    runs_where: impl Fn(&Listed) -> bool,
) -> Listed {
    let mut shown = None;
    let listed = async {
        while let Some(event) = providers.recv().await {
            let config = match event["type"].as_str() {
                Some("snapshot") => &event["config"],
                Some("providerStatuses") => &event["payload"],
                _ => continue,
            };
            let provider = provider_of(config, instance);
            shown = provider.map(|provider| {
                let key = provider["continuation"]["groupKey"].as_str()?;
                Some(real(Path::new(key.split_once(":home:")?.1)))
            });
            if runs_where(&shown) {
                break;
            }
        }
    };
    let _ = tokio::time::timeout_at(until, listed).await;
    shown
}

fn real(home: &Path) -> PathBuf {
    std::fs::canonicalize(home).unwrap_or_else(|_| home.to_owned())
}

fn signing_in(state: &Value) -> bool {
    sign_in_of(state).phase.active()
}

fn offers(state: &Value) -> bool {
    state["methods"].is_array()
}

async fn offered(stream: &mut Subscription, until: Instant) -> bool {
    let offer = async {
        let mut signed_in = false;
        while let Some(state) = stream.recv().await {
            signed_in = signing_in(&state);
            if signed_in || offers(&state) {
                break;
            }
        }
        signed_in
    };
    tokio::time::timeout_at(until, offer)
        .await
        .unwrap_or_default()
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
        Failure::Refused(why, _) => why,
        Failure::ConnectionLost => "T3 ended the provider's setup status.".to_owned(),
    }
}

async fn keep(
    t3: &Client,
    tag: &str,
    instance: &str,
    mut half: Result<Subscription, Failure>,
    tell: impl Fn(&Value),
) {
    while rebuilding(&half) {
        tokio::time::sleep(LONG_REBUILD_PAUSE).await;
        half = opened(t3, tag, instance).await.map(|(state, stream)| {
            tell(&state);
            stream
        });
    }
    match half {
        Ok(mut stream) => {
            while let Some(state) = stream.recv().await {
                tell(&state);
            }
        }
        Err(Failure::Refused(..)) => std::future::pending().await,
        Err(Failure::ConnectionLost) => {}
    }
}

fn rebuilding<T>(half: &Result<T, Failure>) -> bool {
    matches!(half, Err(Failure::Refused(why, _)) if why == REBUILT)
}

pub(crate) async fn follow(
    t3: &Client,
    signs: &SignIns,
    instance: &str,
    client: &SetupClient,
) -> Result<Watch<ProviderSetup>, String> {
    let mut tries = 1;
    let (installs, auths) = loop {
        let halves = tokio::join!(opened(t3, INSTALL, instance), opened(t3, AUTH, instance),);
        if tries == REBUILD_TRIES || !(rebuilding(&halves.0) || rebuilding(&halves.1)) {
            break halves;
        }
        tries += 1;
        tokio::time::sleep(REBUILD_PAUSE).await;
    };
    let (installs, auths) = match (installs, auths) {
        (Err(Failure::Refused(..)), Err(failure))
        | (Err(failure @ Failure::ConnectionLost), _)
        | (_, Err(failure @ Failure::ConnectionLost)) => return Err(why(failure)),
        halves => halves,
    };
    let (t3, instance, client) = (t3.clone(), instance.to_owned(), client.clone());
    let owners = signs.owners.clone();
    let asked = instance.clone();
    let shown = move |state: &Value| {
        let sign_in = sign_in_of(state);
        if sign_in.phase.active() && lock(&owners).get(&asked) != Some(&client) {
            return ProviderSignIn {
                flow: None,
                step: None,
                message: Some(ELSEWHERE.to_owned()),
                ..sign_in
            };
        }
        sign_in
    };
    let mut setup = ProviderSetup::default();
    let installs = installs.map(|(state, stream)| {
        setup.install = Some(install_of(&state));
        stream
    });
    let auths = auths.map(|(state, stream)| {
        setup.sign_in = Some(shown(&state));
        stream
    });
    let (sender, latest) = tokio::sync::watch::channel(setup);
    let task = tokio::spawn(async move {
        let install = |state: &Value| {
            sender.send_modify(|setup| setup.install = Some(install_of(state)));
        };
        let sign_in = |state: &Value| {
            sender.send_modify(|setup| setup.sign_in = Some(shown(state)));
        };
        tokio::select! {
            () = keep(&t3, INSTALL, &instance, installs, install) => {}
            () = keep(&t3, AUTH, &instance, auths, sign_in) => {}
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

fn sign_in_of(state: &Value) -> ProviderSignIn {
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
            .then(|| step_of(state))
            .flatten(),
    }
}

fn step_of(state: &Value) -> Option<SignInStep> {
    let interaction = &state["interaction"];
    let code_only = || {
        let mut fields = each(&interaction["fields"]);
        fields.next().is_some_and(|field| {
            field["name"] == CODE_FIELD && field["secret"] != true && fields.next().is_none()
        })
    };
    let (url, paste) = match interaction["type"].as_str() {
        None if interaction.is_null() => (&state["authorizationUrl"], Some(PastedBack::Address)),
        Some("deviceCode") => (&interaction["url"], None),
        Some("browser") => {
            let paste = match interaction["callbackKind"].as_str() {
                Some("code") => PastedBack::Code,
                _ => PastedBack::Address,
            };
            let accepts = interaction["acceptsCallback"] == true;
            (&interaction["url"], accepts.then_some(paste))
        }
        Some("credentials") if state["authorizationUrl"].is_string() && code_only() => {
            (&state["authorizationUrl"], Some(PastedBack::Code))
        }
        _ => return Some(SignInStep::Typed),
    };
    let Some(url) = safe_address(url.as_str()?) else {
        return Some(SignInStep::UnsafeLink);
    };
    let url = Secret::from(url);
    if interaction["type"] == "deviceCode" {
        return Some(SignInStep::DeviceCode {
            url,
            code: text(&interaction["userCode"]).into(),
        });
    }
    Some(SignInStep::Browser {
        id: text(&interaction["id"]),
        url,
        consent: interaction["requiresConsent"] == true,
        paste,
    })
}

pub(crate) fn safe_address(address: &str) -> Option<String> {
    let misleading = |c: char| c == '\\' || c.is_whitespace() || c.is_control();
    if address.contains(misleading) || visible_name(address) != address {
        return None;
    }
    let url = Url::parse(address).ok()?;
    let plain = url.scheme() == "https"
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none();
    plain.then(|| url.into())
}
