use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{each, text};
use crate::ShownName;
use crate::git::shown;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProviderLabel {
    pub instance: String,
    pub driver: String,
    pub name: ShownName,
    pub told_apart: bool,
    pub models: Vec<ModelLabel>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ModelLabel {
    pub id: String,
    pub name: ShownName,
}

fn enabled(provider: &Value) -> bool {
    provider["enabled"].as_bool().unwrap_or(true)
}

fn colored(provider: &Value) -> bool {
    provider["accentColor"]
        .as_str()
        .and_then(|color| color.trim().strip_prefix('#'))
        .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|digit| digit.is_ascii_hexdigit()))
}

fn looks_alike(provider: &Value, other: &Value) -> bool {
    other["driver"] == provider["driver"]
        && (enabled(other) || !enabled(provider))
        && (provider["driver"] != "acpRegistry"
            || other["acpRegistryAgentId"] == provider["acpRegistryAgentId"])
}

pub(super) fn provider_labels(providers: &Value) -> Vec<ProviderLabel> {
    each(providers)
        .map(|provider| ProviderLabel {
            instance: text(&provider["instanceId"]),
            driver: text(&provider["driver"]),
            name: super::provider_name(provider).into(),
            told_apart: colored(provider)
                || each(providers)
                    .filter(|other| looks_alike(provider, other))
                    .nth(1)
                    .is_some(),
            models: each(&provider["models"])
                .map(|model| ModelLabel {
                    id: text(&model["slug"]),
                    name: super::short_model_name(model, provider)
                        .map_or_else(|| shown(&model["name"]), ShownName::from),
                })
                .collect(),
        })
        .collect()
}
