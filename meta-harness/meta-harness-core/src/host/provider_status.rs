use crate::host::each;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Host;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderStatusKey {
    Disabled,
    Neutral,
    Ready,
    Warning,
    Error,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProviderStatus {
    pub instance: String,
    pub name: String,
    pub enabled: bool,
    pub status: ProviderStatusKey,
    pub headline: String,
    pub detail: Option<String>,
    pub version: Option<String>,
    #[serde(default)]
    pub driver: String,
    #[serde(default)]
    pub usage_access: Option<bool>,
}

impl Host {
    pub async fn provider_statuses(&self) -> Result<Vec<ProviderStatus>, String> {
        let config = self.config().await?;
        let instances = &config["settings"]["providerInstances"];
        Ok(each(&config["providers"])
            .map(|provider| status_of(provider, instances))
            .collect())
    }
}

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

fn auth_label(auth: &Value) -> Option<String> {
    if auth["type"] == "customEndpoint" {
        return Some("Custom API endpoint".to_owned());
    }
    auth["label"]
        .as_str()
        .or_else(|| auth["type"].as_str())
        .map(str::to_owned)
}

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

fn version_label(version: &Value) -> Option<String> {
    let version = version.as_str().filter(|text| !text.is_empty())?;
    Some(if version.starts_with(|c: char| c.is_ascii_digit()) {
        format!("v{version}")
    } else {
        version.to_owned()
    })
}

fn status_of(provider: &Value, instances: &Value) -> ProviderStatus {
    let instance = provider["instanceId"].as_str().unwrap_or_default();
    let enabled = provider["enabled"].as_bool().unwrap_or(true);
    let (headline, detail) = summary(provider, enabled);
    ProviderStatus {
        instance: instance.to_owned(),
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
        driver: provider["driver"].as_str().unwrap_or_default().to_owned(),
        usage_access: match instances[instance]["usageAccess"].as_str() {
            Some("allowed") => Some(true),
            Some("denied") => Some(false),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{ProviderStatusKey, status_of};

    #[test]
    fn a_provider_reports_the_state_its_checks_found() {
        let cases = [
            (
                json!({"enabled": false, "status": "ready"}),
                ProviderStatusKey::Disabled,
                "Disabled",
            ),
            (
                json!({"installed": false, "status": "warning"}),
                ProviderStatusKey::Warning,
                "Not found",
            ),
            (
                json!({"installed": true, "status": "ready", "auth": {"status": "unauthenticated", "label": "Work"}}),
                ProviderStatusKey::Ready,
                "Not authenticated · Work",
            ),
            (
                json!({"driver": "antigravity", "installed": true, "status": "warning", "auth": {"status": "unknown"}}),
                ProviderStatusKey::Neutral,
                "Installed · Sign-in not checked",
            ),
            (
                json!({"installed": true, "status": "error"}),
                ProviderStatusKey::Error,
                "Unavailable",
            ),
            (
                json!({"installed": true, "status": "ready", "auth": {"status": "authenticated", "email": "a@b.c"}}),
                ProviderStatusKey::Ready,
                "Authenticated as a@b.c",
            ),
        ];
        for (provider, key, headline) in cases {
            let status = status_of(&provider, &json!({}));
            assert_eq!(
                (status.status, status.headline.as_str()),
                (key, headline),
                "{provider}"
            );
        }
        assert_eq!(
            status_of(&json!({"version": "1.2.3"}), &json!({}))
                .version
                .as_deref(),
            Some("v1.2.3")
        );
        assert_eq!(
            status_of(&json!({"version": "beta"}), &json!({}))
                .version
                .as_deref(),
            Some("beta")
        );
        let instances =
            json!({"work": {"usageAccess": "allowed"}, "home": {"usageAccess": "denied"}});
        for (instance, access) in [("work", Some(true)), ("home", Some(false)), ("new", None)] {
            let provider = json!({"instanceId": instance, "driver": "codex"});
            let status = status_of(&provider, &instances);
            assert_eq!(
                (status.driver.as_str(), status.usage_access),
                ("codex", access)
            );
        }
    }
}
