use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Host;
use super::limit_sources::{self, LimitSource};
use super::provider_instances::stored_instance;
use crate::store::now_ms;
use crate::t3::answer::{Answer, answers, clean, each, given, later, text, trimmed};
use crate::t3::config::provider_of;
use crate::t3::{iso, millis};
use crate::thread::details::{UsageLimits, usage_limits};
use crate::{ShownName, ShownText};

const DAY_MS: u64 = 86_400_000;
const MINUTE_MS: u64 = 60_000;

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct UsagePeriod {
    pub since_day: String,
    pub until_day: String,
    pub time_zone: String,
    pub since_time: Option<String>,
    pub until_time: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UsageRead {
    #[default]
    Provisional,
    Complete,
    Refresh,
}

answers! {
    #[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
    pub struct UsageSummary of "server.getUsageSummary" {
        pub read_at_ms: u64 = "readAt" => sent_at,
        pub buckets: Vec<UsageBucket>,
        pub sources: Vec<UsageSource>,
        pub pricing_source: Option<String> = "pricing.source" => trimmed,
        pub priced_at_ms: Option<u64> = "pricing.fetchedAt" => millis,
        #[serde(default)]
        pub prices_stale: bool = "pricing.status" => cached,
        pub chatgpt_sharing: bool => later,
        pub access_requests: Vec<UsageAccessRequest> => later,
        pub access_problem: Option<String> => later,
    }

    #[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
    pub struct TokenSplit {
        pub uncached: u64 = "uncachedInputTokens",
        pub cached: u64 = "cachedInputTokens",
        pub cache_creation: u64 = "cacheCreationTokens",
        pub output: u64 = "outputTokens",
    }

    #[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
    pub struct CategoryCost {
        pub input: f64,
        pub cache_read: f64 = "cacheRead",
        pub cache_write: f64 = "cacheWrite",
        pub output: f64,
    }

    #[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
    pub struct UsageBucket {
        pub day: String,
        pub hour_start: Option<String> = "hourStart" => trimmed,
        pub provider: ShownName,
        pub model: ShownName,
        pub source_path: Option<String> = "sourcePath" => trimmed,
        pub split: TokenSplit = "totals",
        pub reasoning: u64 = "totals.reasoningTokens",
        pub cost_usd: f64 = "costUsd",
        pub cache_savings_usd: f64 = "cacheSavingsUsd",
        pub category_cost: Option<CategoryCost> = "categoryCostUsd",
        pub fast_cost_usd: f64 = "fastCostUsd",
        pub ultrafast_cost_usd: f64 = "ultrafastCostUsd",
        pub speed_premium_usd: f64 = "speedPremiumUsd",
        pub records: u64,
        pub unpriced_records: u64 = "unpricedRecords",
        pub unpriced_tokens: Option<u64> = "unpricedTokens",
    }

    #[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
    pub struct UsageSource {
        pub host_id: String = "fingerprint.hostId",
        pub provider: String = "fingerprint.provider",
        pub home_path: String = "fingerprint.resolvedHomePath",
        pub volume_id: String = "fingerprint.volumeId",
        pub physical_source_id: Option<String> = "fingerprint.physicalSourceId" => trimmed,
        pub status: String,
        pub malformed_records: u64 = "malformedRecords",
        pub distinct_sessions: u64 = "distinctSessions",
        pub message: Option<String> = "message" => trimmed,
        pub refreshing: bool,
    }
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
    pub driver: ShownName,
    pub name: Option<ShownName>,
}

impl std::fmt::Debug for UsageAccessRequest {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("UsageAccessRequest")
            .field("driver", &self.driver)
            .finish_non_exhaustive()
    }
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
    pub warning: Option<ShownText>,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct ProviderLimits {
    pub provider: String,
    pub limits: UsageLimits,
    pub account: LimitsAccount,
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

answers! {
    #[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
    pub struct LimitsAccount of "server.getConfig.providers.[]" {
        pub instance: String = "instanceId",
        pub driver: ShownName = "driver" => clean,
        pub name: Option<ShownName> = "displayName" => trimmed,
        pub email: Option<ShownName> = "auth.email" => trimmed,
        pub plan: Option<ShownName> = "auth.label" => trimmed,
        pub workspace_id: Option<String> = "auth.workspaceId" => trimmed,
        pub accent_color: Option<String> = "accentColor" => trimmed,
        pub credential_fingerprint: Option<String> = "usageLimits.credentialFingerprint" => trimmed,
        pub endpoint: Option<String> = "auth.endpoint" => trimmed,
        pub checked_at_ms: Option<u64> = "usageLimits.checkedAt" => millis,
        pub quiet: bool => quiet,
        pub zero_spend_cap: bool = "usageLimits.zeroSpendCap",
        pub external: Option<ExternalUsage> => external,
        pub reset_credits: Option<ResetCredits> = "usageLimits.resetCredits",
    }

    #[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
    pub struct ResetCredits {
        pub available: u64 = "availableCount" required,
        pub next_expires_at_ms: Option<u64> = "nextExpiresAt" => millis,
        pub next_credit_id: Option<String> = "nextCreditId" => trimmed,
        pub options: Option<Vec<ResetCreditOption>>,
    }

    #[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
    pub struct ResetCreditOption {
        pub credit_id: String = "creditId" nonblank => clean,
        pub label: ShownName = "label" nonblank => clean,
        pub description: ShownText = "description" nonblank => clean,
        pub available: u64 = "availableCount" required,
        pub expires_at_ms: Option<u64> = "expiresAt" => millis,
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ExternalUsage {
    pub label: ShownName,
    pub url: String,
    pub message: Option<ShownText>,
}

fn sent_at(value: &Value) -> u64 {
    millis(value).unwrap_or_default()
}

fn cached(status: &Value) -> bool {
    status == "cached"
}

fn quiet(provider: &Value) -> bool {
    let limits = &provider["usageLimits"];
    let unavailable = &limits["unavailable"];
    unavailable["reason"] == "unsupported"
        && (unavailable["message"].is_null() || given(&limits["externalUsage"]))
}

fn external(provider: &Value) -> Option<ExternalUsage> {
    let limits = &provider["usageLimits"];
    let signed_in = provider["auth"]["status"] == "authenticated";
    let external = signed_in.then(|| &limits["externalUsage"])?;
    Some(ExternalUsage {
        label: trimmed(&external["label"])?,
        url: trimmed(&external["url"])?,
        message: trimmed(&limits["unavailable"]["message"]),
    })
}

impl Host {
    pub async fn usage(
        &self,
        period: &UsagePeriod,
        how: UsageRead,
    ) -> Result<UsageSummary, String> {
        let failed = how == UsageRead::Refresh
            && self
                .client
                .call("server.refreshUsageRates", json!({}))
                .await
                .is_err();
        let bounds = match (&period.since_time, &period.until_time) {
            (Some(since), Some(until)) => Some((since, until)),
            (None, None) => None,
            _ => return Err("A usage period needs both of its times or neither.".to_owned()),
        };
        let config = self.config().await?;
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
        let reply = self.client.call("server.getUsageSummary", input).await?;
        let mut summary = UsageSummary::of(&reply);
        summary.prices_stale |= failed;
        if each(&reply["accessRequests"]).next().is_some() {
            match self.config().await {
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

    pub async fn usage_limits(&self, fresh: bool) -> Result<Vec<ProviderLimits>, String> {
        self.limits_at(fresh, now_ms()).await
    }

    pub async fn usage_prices(&self) -> Result<UsagePrices, String> {
        let config = self.config().await?;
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

    pub async fn set_usage_prices(&self, changes: &[UsagePriceChange]) -> Result<(), String> {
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
        self.update_settings(Value::Object(patch)).await
    }

    pub(crate) async fn limits_at(
        &self,
        fresh: bool,
        now_ms: u64,
    ) -> Result<Vec<ProviderLimits>, String> {
        let wanted = json!({"limitsOnly": true, "fresh": fresh});
        self.ask("server.refreshProviders", wanted).await?;
        let config = self.config().await?;
        let mut limits = host_limits(&config, now_ms);
        limits.extend(limit_sources::limits(&self.client, &config, now_ms).await);
        Ok(limits)
    }

    pub async fn set_usage_access(
        &self,
        instance: &str,
        allowed: bool,
        how: UsageAnswer,
    ) -> Result<bool, String> {
        let _edit = self.provider_edits.lock().await;
        let config = self.config().await?;
        let stored = &config["settings"]["providerInstances"][instance];
        if how == UsageAnswer::First && !stored["usageAccess"].is_null() {
            return Ok(false);
        }
        let mut entry = stored_instance(&config, instance)?;
        entry["usageAccess"] = json!(if allowed { "allowed" } else { "denied" });
        self.client
            .change_instance(json!({}), "upsert", instance, Some(entry))
            .await?;
        Ok(true)
    }

    pub async fn use_reset_credit(
        &self,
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
        let answer = self
            .client
            .call("provider.consumeResetCredit", input)
            .await?;
        Ok(ResetCreditUse {
            outcome: trimmed(&answer["outcome"]).ok_or("T3 did not say what the reset did.")?,
            warning: trimmed(&answer["warning"]),
        })
    }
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
                account: LimitsAccount::of(provider),
                source: None,
            })
        })
        .collect()
}

const MAX_STALE_MS: u64 = 60_000;

fn unanswered(requests: &Value, config: &Value) -> Vec<UsageAccessRequest> {
    each(requests)
        .filter_map(|request| {
            let instance = request["instanceId"].as_str()?;
            let provider = provider_of(config, instance)?;
            let answered =
                !config["settings"]["providerInstances"][instance]["usageAccess"].is_null();
            (!answered && provider["enabled"] != false).then(|| UsageAccessRequest {
                instance: instance.to_owned(),
                driver: text(&provider["driver"]).into(),
                name: trimmed(&provider["displayName"]),
            })
        })
        .collect()
}

fn prices_of(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
    value.as_object().into_iter().flatten()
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
