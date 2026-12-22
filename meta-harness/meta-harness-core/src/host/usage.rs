use crate::host::each;
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Host;
use super::limit_sources::{self, LimitSource};
use crate::git::text;
use crate::store::now_ms;
use crate::t3::{Client, iso, millis};
use crate::thread::details::{UsageLimits, usage_limits};

const DAY_MS: u64 = 86_400_000;
const MINUTE_MS: u64 = 60_000;

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct UsagePeriod {
    pub since_day: String,
    pub until_day: String,
    pub time_zone: String,
    #[serde(default)]
    pub since_time: Option<String>,
    #[serde(default)]
    pub until_time: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UsageRead {
    #[default]
    Provisional,
    Complete,
    Refresh,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct UsageSummary {
    pub read_at_ms: u64,
    pub buckets: Vec<UsageBucket>,
    pub sources: Vec<UsageSource>,
    pub pricing_source: Option<String>,
    pub priced_at_ms: Option<u64>,
    #[serde(default)]
    pub chatgpt_sharing: bool,
    #[serde(default)]
    pub access_requests: Vec<UsageAccessRequest>,
    #[serde(default)]
    pub access_problem: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UsageAnswer {
    #[default]
    First,
    Change,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
pub struct UsageAccessRequest {
    pub instance: String,
    pub driver: String,
    pub name: Option<String>,
}

impl std::fmt::Debug for UsageAccessRequest {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("UsageAccessRequest")
            .field("driver", &self.driver)
            .finish_non_exhaustive()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenSplit {
    pub uncached: u64,
    pub cached: u64,
    pub cache_creation: u64,
    pub output: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct CategoryCost {
    pub input: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub output: f64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct UsageBucket {
    pub day: String,
    pub hour_start: Option<String>,
    pub provider: String,
    pub model: String,
    pub source_path: Option<String>,
    pub split: TokenSplit,
    pub reasoning: u64,
    pub cost_usd: f64,
    pub cache_savings_usd: f64,
    pub category_cost: Option<CategoryCost>,
    pub fast_cost_usd: f64,
    pub ultrafast_cost_usd: f64,
    pub speed_premium_usd: f64,
    pub records: u64,
    pub unpriced_records: u64,
    pub unpriced_tokens: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct UsageSource {
    pub host_id: String,
    pub provider: String,
    pub home_path: String,
    pub volume_id: String,
    pub physical_source_id: Option<String>,
    pub status: String,
    pub malformed_records: u64,
    pub distinct_sessions: u64,
    pub message: Option<String>,
    pub refreshing: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct UsagePrices {
    pub models: Vec<ModelPrice>,
    pub aliases: Vec<ModelAlias>,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct ModelPrice {
    pub model: String,
    pub input: f64,
    pub output: f64,
    pub cache_read: Option<f64>,
    pub cache_write: Option<f64>,
}

impl std::fmt::Debug for ModelPrice {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("ModelPrice")
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelAlias {
    pub model: String,
    pub counted_as: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum UsagePriceChange {
    Price(ModelPrice),
    RemovePrice(String),
    Alias(ModelAlias),
    RemoveAlias(String),
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ResetCreditUse {
    pub outcome: String,
    pub warning: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct ProviderLimits {
    pub provider: String,
    pub limits: UsageLimits,
    #[serde(default)]
    pub account: LimitsAccount,
    #[serde(default)]
    pub source: Option<LimitSource>,
}

impl std::fmt::Debug for ProviderLimits {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("ProviderLimits")
            .field("driver", &self.account.driver)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
pub struct LimitsAccount {
    pub instance: String,
    pub driver: String,
    pub name: Option<String>,
    pub email: Option<String>,
    pub plan: Option<String>,
    pub workspace_id: Option<String>,
    pub accent_color: Option<String>,
    pub credential_fingerprint: Option<String>,
    #[serde(default)]
    pub endpoint: Option<String>,
    pub checked_at_ms: Option<u64>,
    pub quiet: bool,
    pub zero_spend_cap: bool,
    pub external: Option<ExternalUsage>,
    pub reset_credits: Option<ResetCredits>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ExternalUsage {
    pub label: String,
    pub url: String,
    pub message: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ResetCredits {
    pub available: u64,
    pub next_expires_at_ms: Option<u64>,
    pub next_credit_id: Option<String>,
    pub options: Option<Vec<ResetCreditOption>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ResetCreditOption {
    pub credit_id: String,
    pub label: String,
    pub description: String,
    pub available: u64,
    pub expires_at_ms: Option<u64>,
}

impl Host {
    pub async fn usage(
        &self,
        period: &UsagePeriod,
        how: UsageRead,
    ) -> Result<UsageSummary, String> {
        read(&self.client, period, how).await
    }

    pub async fn usage_limits(&self, fresh: bool) -> Result<Vec<ProviderLimits>, String> {
        read_limits(&self.client, fresh, now_ms()).await
    }

    pub async fn usage_prices(&self) -> Result<UsagePrices, String> {
        read_prices(&self.client).await
    }

    pub async fn set_usage_prices(&self, changes: &[UsagePriceChange]) -> Result<(), String> {
        write_prices(&self.client, changes).await
    }

    pub async fn set_usage_access(
        &self,
        instance: &str,
        allowed: bool,
        how: UsageAnswer,
    ) -> Result<bool, String> {
        write_access(&self.client, instance, allowed, how).await
    }

    pub async fn use_reset_credit(
        &self,
        instance: &str,
        credit_id: Option<&str>,
        source: Option<&str>,
    ) -> Result<ResetCreditUse, String> {
        use_reset_credit(&self.client, instance, credit_id, source).await
    }
}

pub(crate) async fn read_limits(
    client: &Client,
    fresh: bool,
    now_ms: u64,
) -> Result<Vec<ProviderLimits>, String> {
    client
        .call(
            "server.refreshProviders",
            json!({"limitsOnly": true, "fresh": fresh}),
        )
        .await?;
    let config = client.call("server.getConfig", json!({})).await?;
    let mut limits = host_limits(&config, now_ms);
    limits.extend(limit_sources::limits(client, &config, now_ms).await?);
    Ok(limits)
}

pub(crate) fn host_limits(config: &Value, now_ms: u64) -> Vec<ProviderLimits> {
    each(&config["providers"])
        .filter(|provider| {
            !provider["usageLimits"].is_null()
                && provider["enabled"] != false
                && provider["installed"] != false
                && provider["availability"] != "unavailable"
        })
        .filter_map(|provider| {
            let instance = provider["instanceId"].as_str()?;
            Some(ProviderLimits {
                provider: provider["displayName"]
                    .as_str()
                    .unwrap_or(instance)
                    .to_owned(),
                limits: usage_limits(config, instance, now_ms)?,
                account: account(provider, instance),
                source: None,
            })
        })
        .collect()
}

pub(crate) fn owned(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn account(provider: &Value, instance: &str) -> LimitsAccount {
    let auth = &provider["auth"];
    let limits = &provider["usageLimits"];
    let unavailable = &limits["unavailable"];
    let external = (auth["status"] == "authenticated")
        .then(|| &limits["externalUsage"])
        .and_then(|external| {
            Some(ExternalUsage {
                label: owned(&external["label"])?,
                url: owned(&external["url"])?,
                message: owned(&unavailable["message"]),
            })
        });
    LimitsAccount {
        instance: instance.to_owned(),
        driver: owned(&provider["driver"]).unwrap_or_default(),
        name: owned(&provider["displayName"]),
        email: owned(&auth["email"]),
        plan: owned(&auth["label"]),
        workspace_id: owned(&auth["workspaceId"]),
        accent_color: owned(&provider["accentColor"]),
        credential_fingerprint: owned(&limits["credentialFingerprint"]),
        endpoint: owned(&auth["endpoint"]),
        checked_at_ms: millis(&limits["checkedAt"]),
        quiet: unavailable["reason"] == "unsupported"
            && (unavailable["message"].is_null() || !limits["externalUsage"].is_null()),
        zero_spend_cap: limits["zeroSpendCap"] == true,
        external,
        reset_credits: reset_credits(&limits["resetCredits"]),
    }
}

pub(crate) fn reset_credits(credits: &Value) -> Option<ResetCredits> {
    Some(ResetCredits {
        available: credits["availableCount"].as_u64()?,
        next_expires_at_ms: millis(&credits["nextExpiresAt"]),
        next_credit_id: owned(&credits["nextCreditId"]),
        options: credits["options"].as_array().map(|options| {
            options
                .iter()
                .filter_map(|option| {
                    Some(ResetCreditOption {
                        credit_id: owned(&option["creditId"])?,
                        label: owned(&option["label"])?,
                        description: owned(&option["description"])?,
                        available: option["availableCount"].as_u64()?,
                        expires_at_ms: millis(&option["expiresAt"]),
                    })
                })
                .collect()
        }),
    })
}

const MAX_STALE_MS: u64 = 60_000;

pub(crate) async fn read(
    client: &Client,
    period: &UsagePeriod,
    how: UsageRead,
) -> Result<UsageSummary, String> {
    if how == UsageRead::Refresh {
        let _ = client.call("server.refreshUsageRates", json!({})).await;
    }
    let bounds = match (&period.since_time, &period.until_time) {
        (Some(since), Some(until)) => Some((since, until)),
        (None, None) => None,
        _ => return Err("A usage period needs both of its times or neither.".to_owned()),
    };
    let config = client.call("server.getConfig", json!({})).await?;
    let mut input = json!({
        "sinceDay": period.since_day,
        "untilDay": period.until_day,
        "timeZone": period.time_zone,
        "resolution": if bounds.is_some() { "hour" } else { "day" },
    });
    if let Some((since, until)) = bounds {
        input["sinceTime"] = json!(since);
        input["untilTime"] = json!(until);
    }
    let filter = &config["settings"]["usageModelFilter"];
    if !filter.is_null() {
        input["modelFilter"] = filter.clone();
    }
    match how {
        UsageRead::Provisional => input["provisional"] = json!(true),
        UsageRead::Complete => {
            input["awaitRefresh"] = json!(true);
            input["maxStaleMs"] = json!(MAX_STALE_MS);
        }
        UsageRead::Refresh => input["awaitRefresh"] = json!(true),
    }
    let reply = client.call("server.getUsageSummary", input).await?;
    let mut summary = summary(&reply);
    if each(&reply["accessRequests"]).next().is_some() {
        match client.call("server.getConfig", json!({})).await {
            Ok(live) => {
                summary.access_requests = unanswered(&reply["accessRequests"], &live);
            }
            Err(problem) => summary.access_problem = Some(problem),
        }
    }
    summary.chatgpt_sharing = each(&config["providers"]).any(|provider| {
        provider["auth"]["status"] == "authenticated"
            && provider["auth"]["subscriptionSharing"] == true
    });
    Ok(summary)
}

fn unanswered(requests: &Value, config: &Value) -> Vec<UsageAccessRequest> {
    each(requests)
        .filter_map(|request| {
            let instance = request["instanceId"].as_str()?;
            let provider = provider_of(config, instance)?;
            let answered =
                !config["settings"]["providerInstances"][instance]["usageAccess"].is_null();
            (!answered && provider["enabled"] != false).then(|| UsageAccessRequest {
                instance: instance.to_owned(),
                driver: text(&provider["driver"]),
                name: owned(&provider["displayName"]),
            })
        })
        .collect()
}

fn provider_of<'a>(config: &'a Value, instance: &str) -> Option<&'a Value> {
    each(&config["providers"]).find(|provider| provider["instanceId"] == instance)
}

pub(crate) async fn write_access(
    client: &Client,
    instance: &str,
    allowed: bool,
    how: UsageAnswer,
) -> Result<bool, String> {
    let config = client.call("server.getConfig", json!({})).await?;
    let stored = &config["settings"]["providerInstances"][instance];
    if how == UsageAnswer::First && !stored["usageAccess"].is_null() {
        return Ok(false);
    }
    let mut entry = if stored.is_object() {
        stored.clone()
    } else {
        let provider = provider_of(&config, instance)
            .ok_or_else(|| format!("The agent host has no provider {instance} any more."))?;
        json!({"driver": provider["driver"]})
    };
    entry["usageAccess"] = json!(if allowed { "allowed" } else { "denied" });
    client
        .call(
            "server.updateSettings",
            json!({"patch": {}, "providerInstanceMutation": {
                "operation": "upsert", "instanceId": instance, "instance": entry,
            }}),
        )
        .await
        .map(|_| true)
}

fn prices_of(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
    value.as_object().into_iter().flatten()
}

pub(crate) async fn read_prices(client: &Client) -> Result<UsagePrices, String> {
    let config = client.call("server.getConfig", json!({})).await?;
    let settings = &config["settings"];
    let models = prices_of(&settings["usagePriceOverrides"])
        .filter_map(|(model, price)| {
            Some(ModelPrice {
                model: model.clone(),
                input: price["inputCostPerMillionTokens"].as_f64()?,
                output: price["outputCostPerMillionTokens"].as_f64()?,
                cache_read: price["cacheReadCostPerMillionTokens"].as_f64(),
                cache_write: price["cacheWriteCostPerMillionTokens"].as_f64(),
            })
        })
        .collect();
    let aliases = prices_of(&settings["usageModelAliases"])
        .filter_map(|(model, counted_as)| {
            Some(ModelAlias {
                model: model.clone(),
                counted_as: counted_as.as_str()?.to_owned(),
            })
        })
        .collect();
    Ok(UsagePrices { models, aliases })
}

pub(crate) async fn write_prices(
    client: &Client,
    changes: &[UsagePriceChange],
) -> Result<(), String> {
    let mut prices = serde_json::Map::new();
    let mut aliases = serde_json::Map::new();
    for change in changes {
        match change {
            UsagePriceChange::Price(price) => {
                let mut rates = json!({
                    "inputCostPerMillionTokens": price.input,
                    "outputCostPerMillionTokens": price.output,
                });
                if let Some(rate) = price.cache_read {
                    rates["cacheReadCostPerMillionTokens"] = json!(rate);
                }
                if let Some(rate) = price.cache_write {
                    rates["cacheWriteCostPerMillionTokens"] = json!(rate);
                }
                prices.insert(price.model.clone(), rates);
            }
            UsagePriceChange::RemovePrice(model) => {
                prices.insert(model.clone(), Value::Null);
            }
            UsagePriceChange::Alias(alias) => {
                aliases.insert(alias.model.clone(), json!(alias.counted_as));
            }
            UsagePriceChange::RemoveAlias(model) => {
                aliases.insert(model.clone(), Value::Null);
            }
        }
    }
    let mut patch = serde_json::Map::new();
    if !prices.is_empty() {
        patch.insert("usagePriceOverrides".into(), Value::Object(prices));
    }
    if !aliases.is_empty() {
        patch.insert("usageModelAliases".into(), Value::Object(aliases));
    }
    if patch.is_empty() {
        return Ok(());
    }
    client
        .call("server.updateSettings", json!({"patch": patch}))
        .await
        .map(|_| ())
}

pub(crate) async fn use_reset_credit(
    client: &Client,
    instance: &str,
    credit_id: Option<&str>,
    source: Option<&str>,
) -> Result<ResetCreditUse, String> {
    let mut input = match source {
        Some(source) => json!({"sourceId": source, "accountId": instance}),
        None => json!({"instanceId": instance}),
    };
    if let Some(credit) = credit_id {
        input["creditId"] = json!(credit);
    }
    let answer = client.call("provider.consumeResetCredit", input).await?;
    Ok(ResetCreditUse {
        outcome: owned(&answer["outcome"]).ok_or("T3 did not say what the reset did.")?,
        warning: owned(&answer["warning"]),
    })
}

pub fn local_time_zone() -> String {
    TimeZone::system().iana_name().unwrap_or("UTC").to_owned()
}

pub fn period(days: u32, now_ms: u64, time_zone: &str) -> Result<UsagePeriod, String> {
    let zone = TimeZone::get(time_zone)
        .map_err(|error| format!("Unknown time zone {time_zone}: {error}"))?;
    let until = now_ms / MINUTE_MS * MINUTE_MS;
    let until_day = local_day(until, &zone)?;
    if days <= 1 {
        let since = until - DAY_MS;
        return Ok(UsagePeriod {
            since_day: local_day(since, &zone)?.to_string(),
            until_day: until_day.to_string(),
            time_zone: time_zone.to_owned(),
            since_time: Some(iso(since)),
            until_time: Some(iso(until)),
        });
    }
    let since_day = Span::new()
        .try_days(i64::from(days - 1))
        .and_then(|span| until_day.checked_sub(span))
        .map_err(|error| error.to_string())?;
    Ok(UsagePeriod {
        since_day: since_day.to_string(),
        until_day: until_day.to_string(),
        time_zone: time_zone.to_owned(),
        since_time: None,
        until_time: None,
    })
}

pub fn current_period(days: u32) -> Result<UsagePeriod, String> {
    period(days, now_ms(), &local_time_zone())
}

fn local_day(ms: u64, zone: &TimeZone) -> Result<jiff::civil::Date, String> {
    let instant = i64::try_from(ms).map_err(|error| error.to_string())?;
    let timestamp = Timestamp::from_millisecond(instant).map_err(|error| error.to_string())?;
    Ok(zone.to_datetime(timestamp).date())
}

fn summary(reply: &Value) -> UsageSummary {
    let buckets = each(&reply["buckets"])
        .map(|bucket| {
            let totals = &bucket["totals"];
            let count = |key: &str| totals[key].as_u64().unwrap_or_default();
            let number = |key: &str| bucket[key].as_f64().unwrap_or_default();
            let category = &bucket["categoryCostUsd"];
            let part = |key: &str| category[key].as_f64().unwrap_or_default();
            UsageBucket {
                day: text(&bucket["day"]),
                hour_start: owned(&bucket["hourStart"]),
                provider: text(&bucket["provider"]),
                model: text(&bucket["model"]),
                source_path: owned(&bucket["sourcePath"]),
                split: TokenSplit {
                    uncached: count("uncachedInputTokens"),
                    cached: count("cachedInputTokens"),
                    cache_creation: count("cacheCreationTokens"),
                    output: count("outputTokens"),
                },
                reasoning: count("reasoningTokens"),
                cost_usd: number("costUsd"),
                cache_savings_usd: number("cacheSavingsUsd"),
                category_cost: category.is_object().then(|| CategoryCost {
                    input: part("input"),
                    cache_read: part("cacheRead"),
                    cache_write: part("cacheWrite"),
                    output: part("output"),
                }),
                fast_cost_usd: number("fastCostUsd"),
                ultrafast_cost_usd: number("ultrafastCostUsd"),
                speed_premium_usd: number("speedPremiumUsd"),
                records: bucket["records"].as_u64().unwrap_or_default(),
                unpriced_records: bucket["unpricedRecords"].as_u64().unwrap_or_default(),
                unpriced_tokens: bucket["unpricedTokens"].as_u64(),
            }
        })
        .collect();
    let sources = each(&reply["sources"])
        .map(|source| {
            let print = &source["fingerprint"];
            UsageSource {
                host_id: text(&print["hostId"]),
                provider: text(&print["provider"]),
                home_path: text(&print["resolvedHomePath"]),
                volume_id: text(&print["volumeId"]),
                physical_source_id: owned(&print["physicalSourceId"]),
                status: text(&source["status"]),
                malformed_records: source["malformedRecords"].as_u64().unwrap_or_default(),
                distinct_sessions: source["distinctSessions"].as_u64().unwrap_or_default(),
                message: owned(&source["message"]),
                refreshing: source["refreshing"] == true,
            }
        })
        .collect();
    let pricing = &reply["pricing"];
    UsageSummary {
        read_at_ms: millis(&reply["readAt"]).unwrap_or_default(),
        buckets,
        sources,
        pricing_source: owned(&pricing["source"]),
        priced_at_ms: millis(&pricing["fetchedAt"]),
        chatgpt_sharing: false,
        access_requests: Vec::new(),
        access_problem: None,
    }
}
