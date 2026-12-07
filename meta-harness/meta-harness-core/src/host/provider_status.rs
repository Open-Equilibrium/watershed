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
}

impl Host {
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

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{ProviderStatusKey, status_of};

    fn read(provider: &Value) -> (ProviderStatusKey, String, Option<String>) {
        let status = status_of(provider);
        (status.status, status.headline, status.detail)
    }

    fn ready(extra: Value) -> Value {
        let mut provider = json!({"instanceId": "codex", "installed": true, "status": "ready"});
        provider
            .as_object_mut()
            .expect("an object")
            .extend(extra.as_object().expect("an object").clone());
        provider
    }

    #[test]
    fn a_provider_reports_the_state_its_checks_found() {
        let cases = [
            (
                json!({"instanceId": "codex", "enabled": false, "status": "ready"}),
                (
                    ProviderStatusKey::Disabled,
                    "Disabled".to_owned(),
                    Some(
                        "This provider is installed but disabled for new sessions in T3 Code."
                            .to_owned(),
                    ),
                ),
            ),
            (
                json!({"instanceId": "codex", "installed": false, "status": "warning"}),
                (
                    ProviderStatusKey::Warning,
                    "Not found".to_owned(),
                    Some("CLI not detected on PATH.".to_owned()),
                ),
            ),
            (
                ready(json!({"auth": {"status": "unauthenticated", "type": "customEndpoint"}})),
                (
                    ProviderStatusKey::Ready,
                    "Not authenticated · Custom API endpoint".to_owned(),
                    None,
                ),
            ),
            (
                ready(
                    json!({"auth": {"status": "unauthenticated", "label": "Work"}, "message": "Sign in first"}),
                ),
                (
                    ProviderStatusKey::Ready,
                    "Not authenticated · Work".to_owned(),
                    Some("Sign in first".to_owned()),
                ),
            ),
            (
                ready(json!({"auth": {"status": "unauthenticated"}})),
                (
                    ProviderStatusKey::Ready,
                    "Not authenticated".to_owned(),
                    None,
                ),
            ),
            (
                json!({"driver": "antigravity", "instanceId": "ag", "installed": true, "status": "warning", "auth": {"status": "unknown"}}),
                (
                    ProviderStatusKey::Neutral,
                    "Installed · Sign-in not checked".to_owned(),
                    None,
                ),
            ),
            (
                json!({"instanceId": "codex", "installed": true, "status": "warning", "auth": {"status": "unknown"}}),
                (
                    ProviderStatusKey::Warning,
                    "Needs attention".to_owned(),
                    Some(
                        "The provider is installed, but the server could not fully verify it."
                            .to_owned(),
                    ),
                ),
            ),
            (
                json!({"instanceId": "codex", "installed": true, "status": "error"}),
                (
                    ProviderStatusKey::Error,
                    "Unavailable".to_owned(),
                    Some("The provider failed its startup checks.".to_owned()),
                ),
            ),
            (
                ready(
                    json!({"auth": {"status": "authenticated", "email": "dev@example.invalid", "label": "Pro"}}),
                ),
                (
                    ProviderStatusKey::Ready,
                    "Authenticated as dev@example.invalid · Pro".to_owned(),
                    None,
                ),
            ),
            (
                ready(json!({"auth": {"status": "authenticated"}})),
                (ProviderStatusKey::Ready, "Authenticated".to_owned(), None),
            ),
            (
                ready(json!({"message": "", "version": "1.2.3"})),
                (ProviderStatusKey::Ready, "Available".to_owned(), None),
            ),
        ];
        for (provider, expected) in cases {
            assert_eq!(read(&provider), expected, "{provider}");
        }
    }

    #[test]
    fn a_provider_version_gets_a_v_prefix_only_when_it_is_numeric() {
        assert_eq!(
            status_of(&json!({"version": "1.2.3"})).version.as_deref(),
            Some("v1.2.3")
        );
        assert_eq!(
            status_of(&json!({"version": "beta"})).version.as_deref(),
            Some("beta")
        );
        assert_eq!(status_of(&json!({"version": ""})).version, None);
    }
}
