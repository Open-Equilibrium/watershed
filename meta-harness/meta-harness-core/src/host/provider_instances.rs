use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Host, each};
use crate::t3::Client;

const TEXT_GENERATION: &str = "textGenerationModelSelection";
const REGISTRY: &str = "acpRegistry";
const MODEL_LENGTH: usize = 256;
const ID_LENGTH: usize = 64;
const LISTING_READS: usize = 40;
const BETWEEN_READS: Duration = Duration::from_millis(250);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct NewInstance {
    pub driver: String,
    pub name: Option<String>,
    pub home: Option<String>,
    pub shadow_home: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InstanceChange {
    Add(NewInstance),
    Remove,
    Enable(bool),
    AddModel(String),
    RemoveModel(String),
    UnusedHomeRead,
}

impl Host {
    pub async fn change_provider(
        &self,
        instance: &str,
        wanted: &InstanceChange,
        prepare: impl FnOnce(&mut Value) -> Result<(), String>,
    ) -> Result<(), String> {
        let _edit = self.provider_edits.lock().await;
        change(&self.client, instance, wanted, prepare).await?;
        for _ in 0..LISTING_READS {
            match self.config().await {
                Ok(config) if !listed(&config, instance, wanted) => {
                    tokio::time::sleep(BETWEEN_READS).await;
                }
                _ => break,
            }
        }
        Ok(())
    }
}

fn listed(config: &Value, instance: &str, wanted: &InstanceChange) -> bool {
    let provider = provider_of(config, instance);
    match wanted {
        InstanceChange::Add(_) => provider.is_some(),
        InstanceChange::Remove => provider.is_none(),
        InstanceChange::Enable(on) => {
            provider.is_some_and(|provider| (provider["enabled"] != false) == *on)
        }
        InstanceChange::AddModel(_)
        | InstanceChange::RemoveModel(_)
        | InstanceChange::UnusedHomeRead => true,
    }
}

pub(super) fn provider_of<'a>(config: &'a Value, instance: &str) -> Option<&'a Value> {
    each(&config["providers"]).find(|provider| provider["instanceId"] == instance)
}

pub(super) fn stored_instance(config: &Value, instance: &str) -> Result<Value, String> {
    let stored = &config["settings"]["providerInstances"][instance];
    if stored.is_object() {
        return Ok(stored.clone());
    }
    let provider = provider_of(config, instance)
        .ok_or_else(|| format!("The agent host has no provider {instance} any more."))?;
    Ok(json!({"driver": provider["driver"]}))
}

pub(crate) async fn save_instance(
    client: &Client,
    patch: Value,
    operation: &str,
    instance: &str,
    entry: Option<Value>,
) -> Result<(), String> {
    let mut mutation = json!({"operation": operation, "instanceId": instance});
    if let Some(entry) = entry {
        mutation["instance"] = entry;
    }
    client
        .call(
            "server.updateSettings",
            json!({"patch": patch, "providerInstanceMutation": mutation}),
        )
        .await
        .map(|_| ())
}

pub(super) fn removable(stored: &Value, instance: &str) -> bool {
    let driver = &stored["driver"];
    stored.is_object() && *driver != instance && *driver != REGISTRY
}

pub(super) fn takes_models(driver: &Value) -> bool {
    *driver != "antigravity"
}

pub(super) fn custom_models(stored: &Value) -> impl Iterator<Item = &str> {
    each(&stored["config"]["customModels"]).filter_map(slug_of)
}

fn slug_of(entry: &Value) -> Option<&str> {
    let slug = entry.as_str().or_else(|| entry["slug"].as_str())?.trim();
    (!slug.is_empty()).then_some(slug)
}

pub(crate) async fn change(
    client: &Client,
    instance: &str,
    wanted: &InstanceChange,
    prepare: impl FnOnce(&mut Value) -> Result<(), String>,
) -> Result<(), String> {
    let config = client.call("server.getConfig", json!({})).await?;
    let settings = &config["settings"];
    let (operation, entry) = match wanted {
        InstanceChange::Add(new) => {
            let mut entry = new_entry(&config, instance, new)?;
            prepare(&mut entry)?;
            ("create", Some(entry))
        }
        InstanceChange::Remove => {
            if !removable(&settings["providerInstances"][instance], instance) {
                return Err(format!("The provider {instance} cannot be removed here."));
            }
            ("remove", None)
        }
        InstanceChange::Enable(on) => {
            let mut entry = stored_instance(&config, instance)?;
            entry["enabled"] = json!(on);
            if let Some(own) = entry.get_mut("config").and_then(Value::as_object_mut) {
                own.remove("enabled");
            }
            ("upsert", Some(entry))
        }
        InstanceChange::AddModel(model) => {
            let mut entry = stored_instance(&config, instance)?;
            let model = new_model(&config, instance, &entry, model)?;
            let mut models = entry["config"]["customModels"].take();
            match models.as_array_mut() {
                Some(models) => models.push(json!(model)),
                None => models = json!([model]),
            }
            entry["config"]["customModels"] = models;
            ("upsert", Some(entry))
        }
        InstanceChange::RemoveModel(model) => {
            let mut entry = stored_instance(&config, instance)?;
            if let Some(models) = entry
                .pointer_mut("/config/customModels")
                .and_then(Value::as_array_mut)
            {
                models.retain(|entry| slug_of(entry) != Some(model));
            }
            ("upsert", Some(entry))
        }
        InstanceChange::UnusedHomeRead => return Ok(()),
    };
    let freed = matches!(
        wanted,
        InstanceChange::Remove | InstanceChange::Enable(false)
    );
    let mut patch = json!({});
    for choice in [
        "fallbackModelSelection",
        "sourceControlWriterModelSelection",
    ] {
        if freed && names(&config, choice, instance) {
            patch[choice] = Value::Null;
        }
    }
    save_instance(client, patch, operation, instance, entry).await?;
    if freed && names(&config, TEXT_GENERATION, instance) {
        let config = client.call("server.getConfig", json!({})).await?;
        if !names(&config, TEXT_GENERATION, instance) {
            let next = &config["settings"][TEXT_GENERATION];
            client
                .call(
                    "server.updateSettings",
                    json!({"patch": {TEXT_GENERATION: next}}),
                )
                .await?;
        }
    }
    Ok(())
}

fn names(config: &Value, choice: &str, instance: &str) -> bool {
    config["settings"][choice]["instanceId"] == instance
}

fn new_model<'a>(
    config: &Value,
    instance: &str,
    entry: &Value,
    model: &'a str,
) -> Result<&'a str, String> {
    let model = model.trim();
    if !takes_models(&entry["driver"]) {
        return Err("This provider takes no custom models.".to_owned());
    }
    if model.is_empty() {
        return Err("Enter a model slug.".to_owned());
    }
    let built_in = provider_of(config, instance).is_some_and(|provider| {
        each(&provider["models"]).any(|known| known["isCustom"] != true && known["slug"] == model)
    });
    if built_in {
        return Err("That model is already built in.".to_owned());
    }
    if model.encode_utf16().count() > MODEL_LENGTH {
        return Err(format!(
            "Model slugs must be {MODEL_LENGTH} characters or less."
        ));
    }
    if custom_models(entry).any(|known| known == model) {
        return Err("That custom model is already saved.".to_owned());
    }
    Ok(model)
}

fn new_entry(config: &Value, instance: &str, new: &NewInstance) -> Result<Value, String> {
    if instance.is_empty() {
        return Err("Instance ID is required.".to_owned());
    }
    if instance.len() > ID_LENGTH {
        return Err(format!(
            "Instance ID must be {ID_LENGTH} characters or fewer."
        ));
    }
    let valid = instance.starts_with(|c: char| c.is_ascii_alphabetic())
        && instance
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    if !valid {
        return Err(
            "Instance ID must start with a letter and use only letters, digits, '-', or '_'."
                .to_owned(),
        );
    }
    let known = provider_of(config, instance).is_some()
        || config["settings"]["providerInstances"][instance].is_object();
    if known {
        return Err(format!("An instance named '{instance}' already exists."));
    }
    let offered = new.driver != REGISTRY
        && each(&config["providers"]).any(|provider| provider["driver"] == new.driver);
    if !offered {
        return Err(format!(
            "A provider of the kind {} cannot be added here.",
            new.driver
        ));
    }
    let mut entry = json!({"driver": new.driver, "enabled": true});
    let filled = |value: &Option<String>| {
        let value = value.as_deref().map(str::trim);
        value
            .filter(|value| !value.is_empty())
            .map(|value| json!(value))
    };
    if let Some(name) = filled(&new.name) {
        entry["displayName"] = name;
    }
    if new.driver == "codex" {
        entry["config"]["setupMode"] = json!("existing");
    }
    if let Some(home) = filled(&new.home) {
        entry["config"]["homePath"] = home;
    }
    if let Some(home) = filled(&new.shadow_home) {
        entry["config"]["shadowHomePath"] = home;
    }
    Ok(entry)
}
