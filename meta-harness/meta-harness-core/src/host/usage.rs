use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Host;
use crate::git::text;
use crate::store::now_ms;
use crate::t3::{Client, iso};
use crate::thread::details::{UsageLimits, usage_limits};

const DAY_MS: u64 = 86_400_000;
const MINUTE_MS: u64 = 60_000;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct UsageReport {
    pub cost_usd: f64,
    pub total_tokens: u64,
    pub providers: Vec<UsageProvider>,
    pub problems: Vec<String>,
    pub sessions: u64,
    pub records: u64,
    pub unpriced_records: u64,
    pub split: TokenSplit,
    pub cache_savings_usd: f64,
    pub points: Vec<UsagePoint>,
    pub pricing_source: Option<String>,
    pub priced_at_ms: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenSplit {
    pub uncached: u64,
    pub cached: u64,
    pub cache_creation: u64,
    pub output: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct UsagePoint {
    pub at: String,
    pub provider: String,
    pub cost_usd: f64,
    pub total_tokens: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct UsageProvider {
    pub provider: String,
    pub cost_usd: f64,
    pub total_tokens: u64,
    pub models: Vec<UsageModel>,
    pub sessions: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct UsageModel {
    pub model: String,
    pub cost_usd: f64,
    pub total_tokens: u64,
    pub unpriced: bool,
    pub records: u64,
    pub unpriced_records: u64,
    pub split: TokenSplit,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProviderLimits {
    pub provider: String,
    pub limits: UsageLimits,
}

impl Host {
    pub async fn usage(&self, days: u32, time_zone: &str) -> Result<UsageReport, String> {
        read(&self.client, days, now_ms(), time_zone).await
    }

    pub async fn usage_limits(&self, fresh: bool) -> Result<Vec<ProviderLimits>, String> {
        read_limits(&self.client, fresh, now_ms()).await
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
    Ok(host_limits(&config, now_ms))
}

pub(crate) fn host_limits(config: &Value, now_ms: u64) -> Vec<ProviderLimits> {
    config["providers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|provider| !provider["usageLimits"].is_null())
        .filter_map(|provider| {
            let instance = provider["instanceId"].as_str()?;
            Some(ProviderLimits {
                provider: provider["displayName"]
                    .as_str()
                    .unwrap_or(instance)
                    .to_owned(),
                limits: usage_limits(config, instance, now_ms)?,
            })
        })
        .collect()
}

pub(crate) async fn read(
    client: &Client,
    days: u32,
    now_ms: u64,
    time_zone: &str,
) -> Result<UsageReport, String> {
    let summary = client
        .call("server.getUsageSummary", window(days, now_ms, time_zone)?)
        .await?;
    Ok(report(&summary))
}

pub fn local_time_zone() -> String {
    TimeZone::system().iana_name().unwrap_or("UTC").to_owned()
}

pub(crate) fn window(days: u32, now_ms: u64, time_zone: &str) -> Result<Value, String> {
    let zone = TimeZone::get(time_zone)
        .map_err(|error| format!("Unknown time zone {time_zone}: {error}"))?;
    let until = now_ms / MINUTE_MS * MINUTE_MS;
    if days <= 1 {
        let since = until - DAY_MS;
        let (since_time, until_time) = (iso(since), iso(until));
        return Ok(json!({
            "sinceDay": local_day(since, &zone)?.to_string(),
            "untilDay": local_day(until, &zone)?.to_string(),
            "timeZone": time_zone,
            "resolution": "hour",
            "sinceTime": since_time,
            "untilTime": until_time,
        }));
    }
    let until_day = local_day(until, &zone)?;
    let since_day = Span::new()
        .try_days(i64::from(days - 1))
        .and_then(|span| until_day.checked_sub(span))
        .map_err(|error| error.to_string())?;
    Ok(json!({
        "sinceDay": since_day.to_string(),
        "untilDay": until_day.to_string(),
        "timeZone": time_zone,
        "resolution": "day",
    }))
}

fn local_day(ms: u64, zone: &TimeZone) -> Result<jiff::civil::Date, String> {
    let instant = i64::try_from(ms).map_err(|error| error.to_string())?;
    let timestamp = Timestamp::from_millisecond(instant).map_err(|error| error.to_string())?;
    Ok(zone.to_datetime(timestamp).date())
}

fn split_of(totals: &Value) -> TokenSplit {
    let count = |key: &str| totals[key].as_u64().unwrap_or_default();
    TokenSplit {
        uncached: count("uncachedInputTokens"),
        cached: count("cachedInputTokens"),
        cache_creation: count("cacheCreationTokens"),
        output: count("outputTokens"),
    }
}

impl TokenSplit {
    fn total(&self) -> u64 {
        self.uncached + self.cached + self.cache_creation + self.output
    }

    fn add(&mut self, other: &TokenSplit) {
        self.uncached += other.uncached;
        self.cached += other.cached;
        self.cache_creation += other.cache_creation;
        self.output += other.output;
    }
}

pub(crate) fn report(summary: &Value) -> UsageReport {
    let mut providers: Vec<UsageProvider> = Vec::new();
    let mut points: Vec<UsagePoint> = Vec::new();
    let mut split = TokenSplit::default();
    let (mut cost_usd, mut cache_savings_usd) = (0.0, 0.0);
    let (mut records, mut unpriced_records) = (0, 0);
    for bucket in summary["buckets"].as_array().into_iter().flatten() {
        let provider = text(&bucket["provider"]);
        let model = text(&bucket["model"]);
        let tokens = split_of(&bucket["totals"]);
        let total = tokens.total();
        let cost = bucket["costUsd"].as_f64().unwrap_or_default();
        let count = bucket["records"].as_u64().unwrap_or_default();
        let unpriced = bucket["unpricedRecords"].as_u64().unwrap_or_default();
        cost_usd += cost;
        cache_savings_usd += bucket["cacheSavingsUsd"].as_f64().unwrap_or_default();
        records += count;
        unpriced_records += unpriced;
        split.add(&tokens);
        let at = bucket["hourStart"]
            .as_str()
            .unwrap_or_else(|| bucket["day"].as_str().unwrap_or_default())
            .to_owned();
        match points
            .iter_mut()
            .find(|point| point.at == at && point.provider == provider)
        {
            Some(point) => {
                point.cost_usd += cost;
                point.total_tokens += total;
            }
            None => points.push(UsagePoint {
                at,
                provider: provider.clone(),
                cost_usd: cost,
                total_tokens: total,
            }),
        }
        let index = match providers.iter().position(|p| p.provider == provider) {
            Some(index) => index,
            None => {
                providers.push(UsageProvider {
                    sessions: sessions_of(summary, Some(&provider)),
                    provider,
                    cost_usd: 0.0,
                    total_tokens: 0,
                    models: Vec::new(),
                });
                providers.len() - 1
            }
        };
        let entry = &mut providers[index];
        entry.cost_usd += cost;
        entry.total_tokens += total;
        match entry.models.iter_mut().find(|m| m.model == model) {
            Some(known) => {
                known.cost_usd += cost;
                known.total_tokens += total;
                known.records += count;
                known.unpriced_records += unpriced;
                known.split.add(&tokens);
            }
            None => entry.models.push(UsageModel {
                model,
                cost_usd: cost,
                total_tokens: total,
                unpriced: false,
                records: count,
                unpriced_records: unpriced,
                split: tokens,
            }),
        }
    }
    for model in providers.iter_mut().flat_map(|p| p.models.iter_mut()) {
        model.unpriced = model.records > 0 && model.unpriced_records >= model.records;
    }
    points.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.provider.cmp(&b.provider)));
    let problems = summary["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|source| source["status"] != "ok")
        .filter_map(|source| source["message"].as_str().map(str::to_owned))
        .collect();
    let pricing = &summary["pricing"];
    UsageReport {
        cost_usd,
        total_tokens: split.total(),
        providers,
        problems,
        sessions: sessions_of(summary, None),
        records,
        unpriced_records,
        split,
        cache_savings_usd,
        points,
        pricing_source: pricing["source"].as_str().map(str::to_owned),
        priced_at_ms: crate::t3::millis(&pricing["fetchedAt"]),
    }
}

fn sessions_of(summary: &Value, provider: Option<&str>) -> u64 {
    summary["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|source| provider.is_none_or(|p| source["fingerprint"]["provider"] == p))
        .map(|source| source["distinctSessions"].as_u64().unwrap_or_default())
        .sum()
}
