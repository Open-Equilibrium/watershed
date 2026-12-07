use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Host;
use crate::git::text;
use crate::store::now_ms;
use crate::t3::{Client, iso};

const DAY_MS: u64 = 86_400_000;
const MINUTE_MS: u64 = 60_000;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct UsageReport {
    pub cost_usd: f64,
    pub total_tokens: u64,
    pub providers: Vec<UsageProvider>,
    pub problems: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct UsageProvider {
    pub provider: String,
    pub cost_usd: f64,
    pub total_tokens: u64,
    pub models: Vec<UsageModel>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct UsageModel {
    pub model: String,
    pub cost_usd: f64,
    pub total_tokens: u64,
    pub unpriced: bool,
}

impl Host {
    pub async fn usage(&self, days: u32, time_zone: &str) -> Result<UsageReport, String> {
        read(&self.client, days, now_ms(), time_zone).await
    }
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
    let since_day = until_day
        .checked_sub(Span::new().days(i64::from(days - 1)))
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

fn tokens_of(totals: &Value) -> u64 {
    [
        "uncachedInputTokens",
        "cachedInputTokens",
        "cacheCreationTokens",
        "outputTokens",
    ]
    .iter()
    .map(|key| totals[*key].as_u64().unwrap_or_default())
    .sum()
}

pub(crate) fn report(summary: &Value) -> UsageReport {
    let mut providers: Vec<UsageProvider> = Vec::new();
    let mut cost_usd = 0.0;
    let mut total_tokens = 0;
    for bucket in summary["buckets"].as_array().into_iter().flatten() {
        let provider = text(&bucket["provider"]);
        let model = text(&bucket["model"]);
        let tokens = tokens_of(&bucket["totals"]);
        let cost = bucket["costUsd"].as_f64().unwrap_or_default();
        let unpriced = bucket["unpricedRecords"].as_u64().unwrap_or_default() > 0;
        cost_usd += cost;
        total_tokens += tokens;
        let index = match providers.iter().position(|p| p.provider == provider) {
            Some(index) => index,
            None => {
                providers.push(UsageProvider {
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
        entry.total_tokens += tokens;
        match entry.models.iter_mut().find(|m| m.model == model) {
            Some(known) => {
                known.cost_usd += cost;
                known.total_tokens += tokens;
                known.unpriced |= unpriced;
            }
            None => entry.models.push(UsageModel {
                model,
                cost_usd: cost,
                total_tokens: tokens,
                unpriced,
            }),
        }
    }
    let problems = summary["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|source| source["status"] != "ok")
        .filter_map(|source| source["message"].as_str().map(str::to_owned))
        .collect();
    UsageReport {
        cost_usd,
        total_tokens,
        providers,
        problems,
    }
}
