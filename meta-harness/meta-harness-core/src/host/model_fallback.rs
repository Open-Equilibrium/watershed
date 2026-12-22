use serde_json::{Value, json};

use super::{Host, ModelChoice, each};
use crate::git::text;
use crate::util::rfc3339_millis;

const FULLY_USED_PERCENT: f64 = 100.0;
const CLAUDE_MODEL_WINDOW: &str = "seven_day_";

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ModelFallback {
    pub choice: ModelChoice,
    pub provider: String,
    pub resets_ms: Option<u64>,
}

fn scope_token(name: &str) -> String {
    name.to_lowercase()
        .split(|letter: char| !letter.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

fn names(list: &Value, wanted: &str) -> bool {
    list.is_null() || each(list).any(|entry| entry == wanted)
}

fn resets_ms(window: &Value) -> Option<i64> {
    rfc3339_millis(window["resetsAt"].as_str()?)
}

fn exhausted_window<'a>(provider: &'a Value, model: &str, now_ms: i64) -> Option<&'a Value> {
    let driver = provider["driver"].as_str().unwrap_or_default();
    let windows: Vec<&Value> = each(&provider["usageLimits"]["windows"]).collect();
    let id = |window: &'a Value| window["id"].as_str().unwrap_or_default();
    let any = |wanted: [&str; 2]| windows.iter().any(|window| wanted.contains(&id(window)));
    let outside_plan = match driver {
        "codex" if any(["primary", "secondary"]) => Some("individual"),
        "claudeAgent" if any(["five_hour", "seven_day"]) => Some("monthly_spend"),
        _ => None,
    };
    let slug = match driver {
        "antigravity" => each(&provider["models"])
            .find(|entry| each(&entry["aliases"]).any(|alias| alias == model))
            .and_then(|entry| entry["slug"].as_str())
            .unwrap_or(model),
        _ => model,
    };
    let sub_provider = model.split('/').next().unwrap_or_default();
    let mut exhausted = windows.iter().copied().filter(|window| {
        Some(id(window)) != outside_plan
            && window["usedPercent"].as_f64().unwrap_or_default() >= FULLY_USED_PERCENT
            && (names(&window["modelIds"], model) || names(&window["modelIds"], slug))
            && names(&window["providerIds"], sub_provider)
            && resets_ms(window).is_none_or(|resets| resets > now_ms)
    });
    match driver {
        "claudeAgent" => {
            let model = scope_token(model);
            exhausted.find(|window| {
                id(window)
                    .strip_prefix(CLAUDE_MODEL_WINDOW)
                    .is_none_or(|scope| model.contains(scope))
            })
        }
        "cursor" => {
            let exhausted: Vec<&Value> = exhausted.collect();
            let used = |wanted: &str| {
                exhausted
                    .iter()
                    .copied()
                    .find(|window| id(window) == wanted)
            };
            let own = ["auto", "default", "grok", "composer"]
                .iter()
                .any(|family| model.starts_with(family));
            used("apiPercentUsed").filter(|_| !own || used("autoPercentUsed").is_some())
        }
        "antigravity" => {
            let gemini = slug.starts_with("gemini-");
            let metered = gemini || slug.starts_with("claude-") || slug.starts_with("gpt-");
            exhausted.find(|window| {
                let of_gemini = id(window).starts_with("gemini-");
                let pooled = of_gemini || id(window).starts_with("3p-");
                !pooled || !metered || of_gemini == gemini
            })
        }
        "opencode" => exhausted
            .find(|window| !id(window).starts_with("go_") || model.starts_with("opencode-go/")),
        _ => exhausted.next(),
    }
}

pub(crate) fn fallback_for(
    config: &Value,
    wanted: &ModelChoice,
    now_ms: i64,
) -> Option<ModelFallback> {
    let choice = ModelChoice::from_t3(&config["settings"]["fallbackModelSelection"])?;
    let provider = |instance: &str| {
        each(&config["providers"]).find(|provider| provider["instanceId"] == instance)
    };
    let limited = provider(&wanted.instance)?;
    let window = exhausted_window(limited, &wanted.model, now_ms)?;
    let next = provider(&choice.instance)?;
    let usable = next["enabled"] == true
        && next["installed"] == true
        && next["auth"]["status"] != "unauthenticated"
        && next["availability"] != "unavailable"
        && next["status"] != "error"
        && next["status"] != "disabled"
        && exhausted_window(next, &choice.model, now_ms).is_none();
    usable.then(|| ModelFallback {
        choice,
        provider: limited["displayName"]
            .as_str()
            .map_or_else(|| text(&limited["instanceId"]), str::to_owned),
        resets_ms: resets_ms(window).and_then(|resets| u64::try_from(resets).ok()),
    })
}

pub(crate) fn switched_off_in(settings: &Value, project: &str, instance: &str) -> bool {
    settings["projectSettingsOverrides"][project]["providerInstances"][instance]["enabled"] == false
}

impl Host {
    pub async fn fallback_model(&self) -> Result<Option<ModelChoice>, String> {
        let config = self.config().await?;
        Ok(ModelChoice::from_t3(
            &config["settings"]["fallbackModelSelection"],
        ))
    }

    pub async fn set_fallback_model(&self, choice: Option<&ModelChoice>) -> Result<(), String> {
        self.update_settings(json!({
            "fallbackModelSelection": choice.map(ModelChoice::to_t3),
        }))
        .await
    }

    pub async fn model_fallback(
        &self,
        wanted: &ModelChoice,
        root: Option<&str>,
    ) -> Result<Option<ModelFallback>, String> {
        let config = self.config().await?;
        let now_ms = i64::try_from(crate::store::now_ms()).unwrap_or(i64::MAX);
        let found = fallback_for(&config, wanted, now_ms);
        let (Some(fallback), Some(root)) = (&found, root) else {
            return Ok(found);
        };
        let off = match self.project_found(root).await? {
            Some((project, ..)) => {
                switched_off_in(&config["settings"], &project, &fallback.choice.instance)
            }
            None => false,
        };
        Ok(found.filter(|_| !off))
    }
}
