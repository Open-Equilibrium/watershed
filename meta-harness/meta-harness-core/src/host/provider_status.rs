use crate::host::each;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Host;
use super::provider_update::{ProviderUpdate, update_of};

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
    #[serde(default)]
    pub update: Option<ProviderUpdate>,
    #[serde(default)]
    pub problem: Option<ProviderProblem>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProviderProblem {
    pub title: String,
    pub message: String,
    pub warning: bool,
}

impl Host {
    pub async fn provider_statuses(&self) -> Result<Vec<ProviderStatus>, String> {
        let config = self.config().await?;
        let instances = &config["settings"]["providerInstances"];
        Ok(each(&config["providers"])
            .map(|provider| status_of(provider, instances))
            .collect())
    }

    pub async fn refresh_provider(&self, instance: &str) -> Result<(), String> {
        self.client
            .call(
                "server.refreshProviders",
                json!({"instanceId": instance, "refreshModels": true}),
            )
            .await
            .map(|_| ())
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

fn driver_label(driver: &str) -> String {
    let mut label = String::new();
    for character in driver.chars() {
        let starts = label.is_empty() || label.ends_with(' ');
        if matches!(character, '_' | '-' | ' ') {
            if !starts {
                label.push(' ');
            }
        } else if starts {
            label.extend(character.to_uppercase());
        } else {
            if character.is_uppercase() && label.ends_with(char::is_lowercase) {
                label.push(' ');
            }
            label.push(character);
        }
    }
    label
}

fn problem(provider: &Value) -> Option<ProviderProblem> {
    let status = provider["status"].as_str().unwrap_or_default();
    if status == "disabled" || provider["enabled"] == false {
        return None;
    }
    let text = |value: &Value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let name = text(&provider["displayName"])
        .unwrap_or_else(|| driver_label(provider["driver"].as_str().unwrap_or_default()));
    let version = provider["version"].as_str().unwrap_or_default();
    let signed_out = provider["auth"]["status"] == "unauthenticated";
    let failed = status == "error";
    let advisory = &provider["compatibilityAdvisory"];
    if !(failed && signed_out) {
        let broken = advisory["status"] == "broken";
        if broken || (status == "ready" && advisory["status"] == "unsupported") {
            return Some(ProviderProblem {
                title: if broken {
                    format!("{name} {version} is known to be broken")
                } else {
                    format!("{name} {version} is unsupported")
                },
                message: text(&advisory["message"]).unwrap_or_else(|| words(provider, &name)),
                warning: !broken,
            });
        }
    }
    if status == "ready" || sign_in_unchecked(provider) {
        return None;
    }
    Some(ProviderProblem {
        title: if failed && signed_out {
            format!("{name} is unauthenticated")
        } else {
            format!("{name} provider status")
        },
        message: words(provider, &name),
        warning: status == "warning",
    })
}

fn words(provider: &Value, name: &str) -> String {
    if let Some(message) = provider["message"].as_str().filter(|text| !text.is_empty()) {
        return message.to_owned();
    }
    if provider["auth"]["status"] == "unauthenticated" {
        return "Sign in via the CLI to authenticate again.".to_owned();
    }
    match provider["status"].as_str() {
        Some("ready") => "No models are available for this provider.".to_owned(),
        Some("error") => format!("{name} provider is unavailable."),
        _ => format!("{name} provider has limited availability."),
    }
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
        update: update_of(provider),
        problem: problem(provider),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{ProviderStatusKey, status_of};

    #[test]
    fn a_provider_problem_reads_as_t3_says_it() {
        let cases = [
            (
                json!({"driver": "claudeAgent", "installed": true, "status": "error", "auth": {"status": "unauthenticated"}}),
                "Claude Agent is unauthenticated",
                "Sign in via the CLI to authenticate again.",
                false,
            ),
            (
                json!({"driver": "codex", "status": "ready", "version": "1.2", "compatibilityAdvisory": {"status": "broken", "message": "Update it."}}),
                "Codex 1.2 is known to be broken",
                "Update it.",
                false,
            ),
            (
                json!({"driver": "codex", "displayName": "Work", "status": "ready", "version": "1.2", "compatibilityAdvisory": {"status": "unsupported"}}),
                "Work 1.2 is unsupported",
                "No models are available for this provider.",
                true,
            ),
            (
                json!({"driver": "open_code", "status": "warning"}),
                "Open Code provider status",
                "Open Code provider has limited availability.",
                true,
            ),
            (
                json!({"driver": "codex", "status": "error"}),
                "Codex provider status",
                "Codex provider is unavailable.",
                false,
            ),
        ];
        for (provider, title, message, warning) in cases {
            let problem = status_of(&provider, &json!({})).problem.expect("a problem");
            assert_eq!(
                (
                    problem.title.as_str(),
                    problem.message.as_str(),
                    problem.warning
                ),
                (title, message, warning)
            );
        }
        for fine in [
            json!({"driver": "codex", "status": "ready"}),
            json!({"driver": "codex", "status": "disabled"}),
            json!({"driver": "codex", "enabled": false, "status": "error"}),
            json!({"driver": "antigravity", "installed": true, "status": "warning", "auth": {"status": "unknown"}}),
        ] {
            assert_eq!(status_of(&fine, &json!({})).problem, None);
        }
    }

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
