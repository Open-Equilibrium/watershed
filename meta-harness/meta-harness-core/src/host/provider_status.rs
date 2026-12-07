//! The provider instances of a host with the status T3 Code's Providers page shows for each.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Host;

/// T3's `ProviderStatusKey`: the colour of a provider's status dot.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderStatusKey {
    Disabled,
    Neutral,
    Ready,
    Warning,
    Error,
}

/// One provider instance, with the headline and detail T3 Code shows for it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProviderStatus {
    pub instance: String,
    pub name: String,
    pub enabled: bool,
    pub status: ProviderStatusKey,
    pub headline: String,
    pub detail: Option<String>,
    pub version: Option<String>,
}

impl Host {
    /// Every provider instance T3 Code lists, with its status.
    pub async fn provider_statuses(&self) -> Result<Vec<ProviderStatus>, String> {
        let config = self.config().await?;
        Ok(config["providers"]
            .as_array()
            .into_iter()
            .flatten()
            .map(status_of)
            .collect())
    }
}

/// T3's `isAntigravitySignInUnchecked`: Antigravity's check verifies installation, not sign-in.
fn sign_in_unchecked(provider: &Value) -> bool {
    provider["driver"] == "antigravity"
        && provider["installed"] == true
        && provider["status"] == "warning"
        && provider["auth"]["status"] == "unknown"
        && matches!(
            provider["auth"]["type"].as_str(),
            None | Some("oauth-personal" | "oauth-business")
        )
}

/// T3's `providerAuthLabel`.
fn auth_label(auth: &Value) -> Option<String> {
    if auth["type"] == "customEndpoint" {
        return Some("Custom API endpoint".to_owned());
    }
    auth["label"]
        .as_str()
        .or_else(|| auth["type"].as_str())
        .map(str::to_owned)
}

/// T3's `getProviderStatusKey`.
fn status_key(provider: &Value, enabled: bool) -> ProviderStatusKey {
    if !enabled {
        return ProviderStatusKey::Disabled;
    }
    if sign_in_unchecked(provider) {
        return ProviderStatusKey::Neutral;
    }
    match provider["status"].as_str() {
        Some("ready") => ProviderStatusKey::Ready,
        Some("error") => ProviderStatusKey::Error,
        Some("disabled") => ProviderStatusKey::Disabled,
        _ => ProviderStatusKey::Warning,
    }
}

/// T3's `getProviderSummary`: the headline and the detail under it, which is the server's message
/// or T3's own words for the state.
fn summary(provider: &Value, enabled: bool) -> (String, Option<String>) {
    let message = provider["message"].as_str().filter(|text| !text.is_empty());
    let fallback = |default: &str| Some(message.unwrap_or(default).to_owned());
    let status = provider["status"].as_str().unwrap_or_default();
    let auth = &provider["auth"];
    if !enabled || status == "disabled" {
        return (
            "Disabled".to_owned(),
            fallback("This provider is installed but disabled for new sessions in T3 Code."),
        );
    }
    if provider["installed"] != true {
        return (
            "Not found".to_owned(),
            fallback("CLI not detected on PATH."),
        );
    }
    if auth["status"] == "unauthenticated" {
        let headline = match auth_label(auth) {
            Some(label) => format!("Not authenticated · {label}"),
            None => "Not authenticated".to_owned(),
        };
        return (headline, message.map(str::to_owned));
    }
    if sign_in_unchecked(provider) {
        return (
            "Installed · Sign-in not checked".to_owned(),
            message.map(str::to_owned),
        );
    }
    if status == "warning" {
        return (
            "Needs attention".to_owned(),
            fallback("The provider is installed, but the server could not fully verify it."),
        );
    }
    if status == "error" {
        return (
            "Unavailable".to_owned(),
            fallback("The provider failed its startup checks."),
        );
    }
    if auth["status"] == "authenticated" {
        let label = auth_label(auth).map(|label| format!(" · {label}"));
        let headline = match auth["email"].as_str() {
            Some(email) => format!("Authenticated as {email}{}", label.unwrap_or_default()),
            None => format!("Authenticated{}", label.unwrap_or_default()),
        };
        return (headline, message.map(str::to_owned));
    }
    ("Available".to_owned(), message.map(str::to_owned))
}

/// T3's `getProviderVersionLabel`, for the versions T3 reports as numbers.
fn version_label(version: &Value) -> Option<String> {
    let version = version.as_str().filter(|text| !text.is_empty())?;
    Some(if version.starts_with(|c: char| c.is_ascii_digit()) {
        format!("v{version}")
    } else {
        version.to_owned()
    })
}

fn status_of(provider: &Value) -> ProviderStatus {
    let enabled = provider["enabled"].as_bool().unwrap_or(true);
    let (headline, detail) = summary(provider, enabled);
    ProviderStatus {
        instance: provider["instanceId"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        name: provider["displayName"]
            .as_str()
            .or_else(|| provider["instanceId"].as_str())
            .unwrap_or_default()
            .to_owned(),
        enabled,
        status: status_key(provider, enabled),
        headline,
        detail,
        version: version_label(&provider["version"]),
    }
}
