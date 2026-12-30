use std::time::Duration;

use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::Mutex;

use super::usage::{LimitsAccount, ProviderLimits, reset_credits};
use super::{Host, each};
use crate::event::Secret;
use crate::git::{shown, text, trimmed};
use crate::t3::{Client, millis};
use crate::thread::details::limits_of;
use crate::util::echoes;
use crate::{ShownName, ShownText};

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LimitSourceKind {
    #[default]
    CliProxy,
    Http,
}

impl LimitSourceKind {
    fn of(value: &Value) -> Self {
        if value == "http" {
            Self::Http
        } else {
            Self::CliProxy
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::CliProxy => "cliproxy",
            Self::Http => "http",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
pub struct LimitSource {
    pub id: String,
    pub kind: LimitSourceKind,
    pub label: ShownName,
    pub origin: Option<String>,
    pub endpoint: Option<String>,
    pub failed: bool,
    pub account: Option<String>,
    pub instance: Option<String>,
    pub models: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
pub struct SavedLimitSource {
    pub id: String,
    pub kind: LimitSourceKind,
    pub label: Option<ShownName>,
    pub url: ShownText,
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct NewLimitSource {
    pub kind: LimitSourceKind,
    pub label: Option<String>,
    pub url: String,
    pub key: Secret,
}

macro_rules! kind_alone_in_debug {
    ($($name:ident),*) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                out.debug_struct(stringify!($name))
                    .field("kind", &self.kind)
                    .finish_non_exhaustive()
            }
        }
    )*};
}

kind_alone_in_debug!(LimitSource, SavedLimitSource, NewLimitSource);

impl Host {
    pub async fn limit_sources(&self) -> Result<Vec<SavedLimitSource>, String> {
        saved(&self.client).await
    }

    pub async fn add_limit_source(&self, source: &NewLimitSource) -> Result<(), String> {
        add(&self.client, &self.settings_edits, source).await
    }

    pub async fn remove_limit_source(&self, id: &str) -> Result<(), String> {
        remove(&self.client, id).await
    }
}

fn entries(config: &Value) -> impl Iterator<Item = (&String, &Value)> {
    config["settings"]["usageLimitSources"]
        .as_object()
        .into_iter()
        .flatten()
}

pub(crate) async fn saved(client: &Client) -> Result<Vec<SavedLimitSource>, String> {
    let config = client.call("server.getConfig", json!({})).await?;
    Ok(entries(&config)
        .map(|(id, source)| SavedLimitSource {
            id: id.clone(),
            kind: LimitSourceKind::of(&source["kind"]),
            label: trimmed(&source["label"]),
            url: shown(&source["url"]),
            enabled: source["enabled"] != false,
        })
        .collect())
}

pub(crate) async fn add(
    client: &Client,
    edits: &Mutex<()>,
    source: &NewLimitSource,
) -> Result<(), String> {
    let (url, key) = (source.url.trim(), source.key.trim());
    let host = checked(source.kind, url, key)?;
    let _edit = edits.lock().await;
    let config = client.call("server.getConfig", json!({})).await?;
    let id = id_for(&config, source.kind, url, &host);
    let mut entry = json!({
        "kind": source.kind.name(), "url": url, "managementKey": key, "enabled": true,
    });
    if let Some(label) = source.label.as_deref().map(str::trim)
        && !label.is_empty()
    {
        entry["label"] = json!(label);
    }
    patch(client, id, entry).await.map_err(|error| {
        if !key.is_empty() && echoes(&error, key) {
            "T3 refused the key.".to_owned()
        } else {
            error
        }
    })
}

pub(crate) async fn remove(client: &Client, id: &str) -> Result<(), String> {
    patch(client, id.to_owned(), Value::Null).await
}

async fn patch(client: &Client, id: String, entry: Value) -> Result<(), String> {
    let sources = Map::from_iter([(id, entry)]);
    client
        .call(
            "server.updateSettings",
            json!({"patch": {"usageLimitSources": sources}}),
        )
        .await
        .map(drop)
}

fn checked(kind: LimitSourceKind, url: &str, key: &str) -> Result<String, String> {
    let parsed = Url::parse(url)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .ok_or("The address must start with http:// or https://.")?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("The address must not contain a user name or password.".to_owned());
    }
    if kind == LimitSourceKind::CliProxy && key.is_empty() {
        return Err("A hub needs its management key.".to_owned());
    }
    Ok(host_of(&parsed).unwrap_or_default())
}

fn host_of(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

fn id_for(config: &Value, kind: LimitSourceKind, url: &str, host: &str) -> String {
    let taken = |id: &str| entries(config).any(|(other, _)| other == id);
    if let Some((id, _)) = entries(config)
        .find(|(_, source)| LimitSourceKind::of(&source["kind"]) == kind && source["url"] == url)
    {
        return id.clone();
    }
    let slug: Vec<_> = host
        .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-')))
        .filter(|part| !part.is_empty())
        .collect();
    let base = format!("{}-{}", kind.name(), slug.join("-").to_lowercase());
    std::iter::once(base.clone())
        .chain((2..).map(|suffix| format!("{base}-{suffix}")))
        .find(|id| !taken(id))
        .unwrap_or(base)
}

const ANSWER: Duration = Duration::from_secs(10);
const UNANSWERED: &str = "T3 did not answer with its usage providers.";

pub(crate) async fn limits(client: &Client, config: &Value, now_ms: u64) -> Vec<ProviderLimits> {
    let enabled: Vec<_> = entries(config)
        .filter(|(_, source)| source["enabled"] != false)
        .collect();
    if enabled.is_empty() {
        return Vec::new();
    }
    let sources = async {
        let mut stream = client
            .stream(
                "subscribeServerConfig",
                json!({"omitKeybindings": true, "usageLimitSources": true}),
            )
            .await?;
        while let Some(event) = stream.recv().await {
            if event["type"] == "usageLimitSourcesUpdated" {
                return Ok(source_limits(&event["payload"]["sources"], now_ms));
            }
        }
        Err(UNANSWERED.to_owned())
    };
    tokio::time::timeout(ANSWER, sources)
        .await
        .unwrap_or_else(|_| Err(UNANSWERED.to_owned()))
        .unwrap_or_else(|error| {
            enabled
                .into_iter()
                .map(|(id, source)| unread(id, source, &error))
                .collect()
        })
}

fn unread(id: &str, source: &Value, error: &str) -> ProviderLimits {
    let label =
        trimmed(&source["label"]).or_else(|| host_of(&Url::parse(source["url"].as_str()?).ok()?));
    failure(
        LimitSource {
            id: id.to_owned(),
            kind: LimitSourceKind::of(&source["kind"]),
            label: label.unwrap_or_else(|| id.to_owned()).into(),
            failed: true,
            ..LimitSource::default()
        },
        error.to_owned(),
    )
}

fn failure(source: LimitSource, notice: String) -> ProviderLimits {
    let mut entry = ProviderLimits {
        provider: source.label.clone().into(),
        source: Some(source),
        ..ProviderLimits::default()
    };
    entry.limits.notice = Some(notice.into());
    entry
}

pub(crate) fn source_limits(sources: &Value, now_ms: u64) -> Vec<ProviderLimits> {
    each(sources)
        .flat_map(|source| {
            let from = LimitSource {
                id: text(&source["id"]),
                kind: LimitSourceKind::of(&source["kind"]),
                label: shown(&source["label"]),
                origin: trimmed(&source["origin"]),
                endpoint: trimmed(&source["endpoint"]),
                failed: trimmed::<String>(&source["error"]).is_some(),
                account: None,
                instance: None,
                models: None,
            };
            let problem = problem(source).map(|notice| failure(from.clone(), notice));
            let accounts =
                each(&source["accounts"]).map(|account| hub_account(&from, account, now_ms));
            let quotas =
                each(&source["quotaAccounts"]).map(|account| quota(&from, source, account, now_ms));
            problem
                .into_iter()
                .chain(accounts)
                .chain(quotas)
                .collect::<Vec<_>>()
        })
        .collect()
}

fn problem(source: &Value) -> Option<String> {
    if let Some(error) = trimmed(&source["error"]) {
        return Some(error);
    }
    if ["accounts", "quotaAccounts"]
        .iter()
        .any(|key| each(&source[*key]).next().is_some())
    {
        return None;
    }
    let unread: Vec<_> = each(&source["unreadProviders"])
        .filter_map(Value::as_str)
        .collect();
    Some(if unread.is_empty() {
        "No accounts reported.".to_owned()
    } else {
        format!(
            "No Codex, Claude, or Grok accounts. Skipped {}.",
            unread.join(", ")
        )
    })
}

fn hub_account(from: &LimitSource, account: &Value, now_ms: u64) -> ProviderLimits {
    let limits = &account["usageLimits"];
    let id = text(&account["id"]);
    let email: Option<String> = trimmed(&account["email"]);
    let file = id.len().saturating_sub(".json".len());
    let name = match id.get(file..) {
        Some(end) if end.eq_ignore_ascii_case(".json") => &id[..file],
        _ => &id,
    };
    ProviderLimits {
        provider: email.clone().unwrap_or_else(|| name.to_owned()),
        limits: limits_of(limits, now_ms),
        account: LimitsAccount {
            instance: id.clone(),
            driver: shown(&account["driver"]),
            email: email.map(ShownName::from),
            plan: trimmed(&account["plan"]),
            workspace_id: trimmed(&account["workspaceId"]),
            credential_fingerprint: trimmed(&limits["credentialFingerprint"]),
            checked_at_ms: millis(&limits["checkedAt"]),
            quiet: limits["unavailable"]["reason"] != "probeFailed",
            zero_spend_cap: limits["zeroSpendCap"] == true,
            reset_credits: reset_credits(&limits["resetCredits"]),
            ..LimitsAccount::default()
        },
        source: Some(LimitSource {
            account: Some(id),
            models: account["models"].as_array().map(|models| {
                models
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            }),
            ..from.clone()
        }),
    }
}

fn quota(from: &LimitSource, source: &Value, account: &Value, now_ms: u64) -> ProviderLimits {
    let id = text(&account["id"]);
    ProviderLimits {
        provider: text(&account["label"]),
        limits: limits_of(account, now_ms),
        account: LimitsAccount {
            instance: id.clone(),
            checked_at_ms: millis(&source["checkedAt"]),
            quiet: true,
            ..LimitsAccount::default()
        },
        source: Some(LimitSource {
            account: Some(id),
            instance: trimmed(&account["providerInstanceId"]),
            ..from.clone()
        }),
    }
}
