use crate::git::trimmed;
use crate::host::each;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Host;
use super::provider_instances::{custom_models, removable, takes_models};
use super::provider_setup::safe_address;
use super::provider_update::{ProviderUpdate, update_of};
use crate::config::UnusedHome;
use crate::{ShownLines, ShownName};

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
    pub driver: String,
    pub usage_access: Option<bool>,
    pub update: Option<ProviderUpdate>,
    pub problem: Option<ProviderProblem>,
    pub setup: Option<SetupOffer>,
    pub custom_models: Option<Vec<ShownName>>,
    pub removable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unused_home: Option<UnusedHome>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SetupNeed {
    Install,
    SignIn,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SetupOffer {
    pub installed: bool,
    pub signed_in: bool,
    pub can_install: bool,
    pub can_sign_in: bool,
    pub missing: Option<SetupNeed>,
    pub install_command: Option<String>,
    pub sign_in_command: Option<String>,
    pub docs: Option<ShownName>,
    pub can_sign_out: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProviderProblem {
    pub title: ShownName,
    pub message: ShownLines,
    pub warning: bool,
}

impl Host {
    pub async fn provider_statuses(
        &self,
        own_login: impl Fn(&str) -> Option<bool>,
    ) -> Result<Vec<ProviderStatus>, String> {
        let config = self.config().await?;
        let instances = &config["settings"]["providerInstances"];
        let system = &config["environment"]["platform"]["os"];
        Ok(each(&config["providers"])
            .map(|provider| {
                let instance = provider["instanceId"].as_str().unwrap_or_default();
                let stored = &instances[instance];
                ProviderStatus {
                    setup: offer_of(provider, stored, system, own_login(instance)),
                    ..status_of(provider, instances)
                }
            })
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

fn offer_of(
    provider: &Value,
    stored: &Value,
    system: &Value,
    own_login: Option<bool>,
) -> Option<SetupOffer> {
    let setup = provider.get("setup").filter(|setup| setup.is_object())?;
    let auth = &provider["auth"]["status"];
    let installed = provider["installed"] == true;
    let can_install = setup["canInstall"] == true;
    let can_sign_in = setup["canAuthenticate"] == true;
    let checking = !installed && provider["status"] == "warning" && *auth == "unknown";
    let missing = if switched_off(provider) || checking {
        None
    } else if !installed {
        can_install.then_some(SetupNeed::Install)
    } else {
        (*auth == "unauthenticated" && can_sign_in).then_some(SetupNeed::SignIn)
    };
    let docs = setup["documentationUrl"].as_str();
    Some(SetupOffer {
        installed,
        signed_in: *auth == "authenticated",
        can_install,
        can_sign_in,
        missing,
        install_command: install_command(provider, stored, *system == "windows")
            .filter(|_| can_install)
            .map(str::to_owned),
        sign_in_command: sign_in_command(provider, stored, own_login).map(str::to_owned),
        docs: docs.and_then(safe_address).map(ShownName::from),
        can_sign_out: provider["auth"]["canLogout"]
            .as_bool()
            .unwrap_or(can_sign_in),
    })
}

fn install_command(provider: &Value, stored: &Value, windows: bool) -> Option<&'static str> {
    let (posix, on_windows) = match provider["driver"].as_str()? {
        "claudeAgent" => (
            "curl -fsSL https://claude.ai/install.sh | bash",
            "irm https://claude.ai/install.ps1 | iex",
        ),
        "codex" if stored["config"]["setupMode"] != "managed" => (
            "curl -fsSL https://chatgpt.com/codex/install.sh | CODEX_NON_INTERACTIVE=1 sh",
            "$env:CODEX_NON_INTERACTIVE='1'; irm https://chatgpt.com/codex/install.ps1 | iex",
        ),
        "antigravity" => (
            "curl -fsSL https://antigravity.google/cli/install.sh | bash",
            "irm https://antigravity.google/cli/install.ps1 | iex",
        ),
        _ => return None,
    };
    Some(if windows { on_windows } else { posix })
}

fn sign_in_command(
    provider: &Value,
    stored: &Value,
    own_login: Option<bool>,
) -> Option<&'static str> {
    let own = |key: &str| {
        let value = stored["config"][key].as_str().unwrap_or_default().trim();
        (!value.is_empty()).then_some(value)
    };
    let driver = provider["driver"].as_str()?;
    let (binary, command) = match driver {
        "claudeAgent" => ("claude", "claude auth login"),
        "codex" => ("codex", "codex login"),
        _ => return None,
    };
    let named = own("homePath").or(own("shadowHomePath")).is_some();
    let elsewhere = own_login.unwrap_or(named && provider["instanceId"] != driver);
    let custom = own("binaryPath").is_some_and(|path| path != binary);
    (!custom && !elsewhere).then_some(command)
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

fn switched_off(provider: &Value) -> bool {
    provider["status"] == "disabled" || provider["enabled"] == false
}

fn problem(provider: &Value) -> Option<ProviderProblem> {
    let status = provider["status"].as_str().unwrap_or_default();
    if switched_off(provider) {
        return None;
    }
    let name = trimmed(&provider["displayName"])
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
                }
                .into(),
                message: trimmed(&advisory["message"])
                    .unwrap_or_else(|| words(provider, &name).into()),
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
        }
        .into(),
        message: words(provider, &name).into(),
        warning: status == "warning",
    })
}

fn words(provider: &Value, name: &str) -> String {
    if let Some(message) = provider["message"].as_str().filter(|text| !text.is_empty()) {
        return message.to_owned();
    }
    let offers = |key: &str| provider["setup"][key] == true;
    if provider["installed"] == false && offers("canInstall") {
        return format!("Open provider setup to install {name} on this environment.");
    }
    if provider["auth"]["status"] == "unauthenticated" {
        return if offers("canAuthenticate") {
            "Open provider setup to sign in."
        } else {
            "Sign in via the CLI to authenticate again."
        }
        .to_owned();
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
        setup: None,
        custom_models: takes_models(&provider["driver"]).then(|| {
            custom_models(&instances[instance])
                .map(ShownName::from)
                .collect()
        }),
        removable: removable(&instances[instance], instance),
        unused_home: None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{ProviderStatusKey, offer_of, status_of};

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
        let unchecked = json!({"driver": "antigravity", "installed": true, "status": "warning",
            "auth": {"status": "unknown"}});
        assert_eq!(status_of(&unchecked, &json!({})).problem, None);
        let renamed = json!({"instanceId": "codex_work", "driver": "codex", "setup": {}});
        let stored = json!({"config": {"homePath": "/managed"}});
        let offer = offer_of(&renamed, &stored, &json!("darwin"), Some(false)).unwrap();
        assert_eq!(offer.sign_in_command.as_deref(), Some("codex login"));
    }
}
