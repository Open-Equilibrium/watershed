use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Host, each, text};
use crate::t3::millis;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateState {
    #[default]
    Idle,
    Queued,
    Running,
    Succeeded,
    Failed,
    Unchanged,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProviderUpdate {
    pub instance: String,
    pub driver: String,
    pub name: String,
    pub version: Option<String>,
    pub latest: Option<String>,
    pub can_update: bool,
    pub state: UpdateState,
    pub finished_ms: Option<u64>,
    pub message: Option<String>,
}

impl Host {
    pub async fn update_provider(&self, instance: &str) -> Result<(), String> {
        let config = self.config().await?;
        let provider = each(&config["providers"])
            .find(|provider| provider["instanceId"] == instance)
            .ok_or_else(|| format!("This host has no provider {instance}."))?;
        self.client
            .call(
                "server.updateProvider",
                json!({"provider": provider["driver"], "instanceId": instance}),
            )
            .await
            .map(|_| ())
    }
}

pub(crate) fn provider_updates(providers: &Value) -> Vec<ProviderUpdate> {
    each(providers).filter_map(update_of).collect()
}

pub(super) fn update_of(provider: &Value) -> Option<ProviderUpdate> {
    let advisory = &provider["versionAdvisory"];
    let blocked = matches!(
        provider["compatibilityAdvisory"]["latestVersionStatus"].as_str(),
        Some("broken" | "unsupported")
    );
    let behind = provider["enabled"] != false && !blocked && advisory["status"] == "behind_latest";
    let update = &provider["updateState"];
    let state = serde_json::from_value(update["status"].clone()).unwrap_or_default();
    if !behind && state == UpdateState::Idle {
        return None;
    }
    let driver = text(&provider["driver"]);
    let text_of = |value: &Value| value.as_str().map(str::to_owned);
    Some(ProviderUpdate {
        instance: text(&provider["instanceId"]),
        name: driver_name(&driver),
        driver,
        version: text_of(&provider["installedVersion"]).or_else(|| text_of(&provider["version"])),
        latest: text_of(&advisory["latestVersion"]),
        can_update: behind && advisory["canUpdate"] == true,
        state,
        finished_ms: millis(&update["finishedAt"]),
        message: text_of(&update["message"]),
    })
}

fn driver_name(driver: &str) -> String {
    match driver {
        "antigravity" => "Antigravity",
        "codex" => "Codex",
        "claudeAgent" => "Claude",
        "cursor" => "Grok Build",
        "grok" => "Grok Build (legacy ACP)",
        "fx" => "fx",
        "kiro" => "Kiro",
        "muse" => "Muse Code",
        "acpRegistry" => "ACP Registry",
        "pi" => "Pi",
        "opencode" => "OpenCode",
        other => other,
    }
    .to_owned()
}
