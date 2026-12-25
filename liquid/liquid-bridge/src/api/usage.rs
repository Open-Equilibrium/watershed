use std::fmt;

use meta_harness_core::{
    ModelAlias, ModelPrice, NAMED_WINDOWS, NewLimitSource, PROVIDERS, Secret, UsageAnswer,
    UsagePriceChange, current_period,
};

use crate::api::details::BridgeUsageLimits;
use crate::api::session::{AgentHost, run};
use crate::mirror::Mirror;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeUsagePeriod {
    pub since_day: String,
    pub until_day: String,
    pub time_zone: String,
    pub since_time: Option<String>,
    pub until_time: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeUsageProvider {
    pub key: String,
    pub driver: String,
    pub name: String,
}

#[flutter_rust_bridge::frb(sync)]
pub fn providers_with_usage() -> Vec<BridgeUsageProvider> {
    PROVIDERS
        .iter()
        .filter_map(|provider| {
            Some(BridgeUsageProvider {
                key: provider.usage?.to_owned(),
                driver: provider.driver.to_owned(),
                name: provider.name.to_owned(),
            })
        })
        .collect()
}

#[flutter_rust_bridge::frb(sync)]
#[must_use]
pub fn plan_capacity(driver: String, window: String, plan: String) -> Option<u32> {
    meta_harness_core::plan_capacity(&driver, &window, &plan)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeNamedWindow {
    pub id: String,
    pub label: String,
    pub description: String,
}

#[flutter_rust_bridge::frb(sync)]
#[must_use]
pub fn named_windows(driver: String) -> Vec<BridgeNamedWindow> {
    NAMED_WINDOWS
        .iter()
        .filter(|window| window.driver == driver)
        .map(|window| BridgeNamedWindow {
            id: window.id.to_owned(),
            label: window.label.to_owned(),
            description: window.description.to_owned(),
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeUsageRead {
    Provisional,
    Complete,
    Refresh,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsageSummary {
    pub read_at_ms: i64,
    pub buckets: Vec<BridgeUsageBucket>,
    pub sources: Vec<BridgeUsageSource>,
    pub pricing_source: Option<String>,
    pub priced_at_ms: Option<i64>,
    pub chatgpt_sharing: bool,
    pub access_requests: Vec<BridgeUsageAccessRequest>,
    pub access_problem: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BridgeUsageAccessRequest {
    pub instance: String,
    pub driver: String,
    pub name: Option<String>,
}

impl fmt::Debug for BridgeUsageAccessRequest {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("BridgeUsageAccessRequest")
            .field("driver", &self.driver)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTokenSplit {
    pub uncached: i64,
    pub cached: i64,
    pub cache_creation: i64,
    pub output: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeCategoryCost {
    pub input: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub output: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsageBucket {
    pub day: String,
    pub hour_start: Option<String>,
    pub provider: String,
    pub model: String,
    pub source_path: Option<String>,
    pub split: BridgeTokenSplit,
    pub reasoning: i64,
    pub cost_usd: f64,
    pub cache_savings_usd: f64,
    pub category_cost: Option<BridgeCategoryCost>,
    pub fast_cost_usd: f64,
    pub ultrafast_cost_usd: f64,
    pub speed_premium_usd: f64,
    pub records: i64,
    pub unpriced_records: i64,
    pub unpriced_tokens: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeUsageSource {
    pub host_id: String,
    pub provider: String,
    pub home_path: String,
    pub shown_path: String,
    pub volume_id: String,
    pub physical_source_id: Option<String>,
    pub status: String,
    pub malformed_records: i64,
    pub distinct_sessions: i64,
    pub message: Option<String>,
    pub refreshing: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsagePrices {
    pub models: Vec<BridgeModelPrice>,
    pub aliases: Vec<BridgeModelAlias>,
}

#[derive(Clone, PartialEq)]
pub struct BridgeModelPrice {
    pub model: String,
    pub input: f64,
    pub output: f64,
    pub cache_read: Option<f64>,
    pub cache_write: Option<f64>,
}

impl fmt::Debug for BridgeModelPrice {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("BridgeModelPrice")
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeModelAlias {
    pub model: String,
    pub counted_as: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsagePriceChanges {
    pub prices: Vec<BridgeModelPrice>,
    pub removed_prices: Vec<String>,
    pub aliases: Vec<BridgeModelAlias>,
    pub removed_aliases: Vec<String>,
}

impl BridgeUsagePriceChanges {
    pub(crate) fn changes(self) -> Vec<UsagePriceChange> {
        let prices = self
            .prices
            .into_iter()
            .map(|price| UsagePriceChange::Price(ModelPrice::from(price)));
        let aliases = self
            .aliases
            .into_iter()
            .map(|alias| UsagePriceChange::Alias(ModelAlias::from(alias)));
        prices
            .chain(
                self.removed_prices
                    .into_iter()
                    .map(UsagePriceChange::RemovePrice),
            )
            .chain(aliases)
            .chain(
                self.removed_aliases
                    .into_iter()
                    .map(UsagePriceChange::RemoveAlias),
            )
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeResetCreditUse {
    pub outcome: String,
    pub warning: Option<String>,
}

#[derive(Clone, PartialEq)]
pub struct BridgeProviderLimits {
    pub provider: String,
    pub limits: BridgeUsageLimits,
    pub account: Option<BridgeLimitsAccount>,
    pub source: Option<BridgeLimitSource>,
}

impl fmt::Debug for BridgeProviderLimits {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("BridgeProviderLimits")
            .field("limits", &self.limits)
            .field("account", &self.account)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct BridgeLimitsAccount {
    pub instance: String,
    pub driver: String,
    pub name: Option<String>,
    pub email: Option<String>,
    pub plan: Option<String>,
    pub workspace_id: Option<String>,
    pub accent_color: Option<String>,
    pub credential_fingerprint: Option<String>,
    pub endpoint: Option<String>,
    pub checked_at_ms: Option<i64>,
    pub quiet: bool,
    pub zero_spend_cap: bool,
    pub external: Option<BridgeExternalUsage>,
    pub reset_credits: Option<BridgeResetCredits>,
}

impl fmt::Debug for BridgeLimitsAccount {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("BridgeLimitsAccount")
            .field("driver", &self.driver)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeLimitSourceKind {
    CliProxy,
    Http,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BridgeLimitSource {
    pub id: String,
    pub kind: BridgeLimitSourceKind,
    pub label: String,
    pub origin: Option<String>,
    pub endpoint: Option<String>,
    pub failed: bool,
    pub account: Option<String>,
    pub instance: Option<String>,
    pub models: Option<Vec<String>>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BridgeSavedLimitSource {
    pub id: String,
    pub kind: BridgeLimitSourceKind,
    pub label: Option<String>,
    pub url: String,
    pub enabled: bool,
}

impl fmt::Debug for BridgeLimitSource {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("BridgeLimitSource")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for BridgeSavedLimitSource {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("BridgeSavedLimitSource")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeExternalUsage {
    pub label: String,
    pub url: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeResetCredits {
    pub available: i64,
    pub next_expires_at_ms: Option<i64>,
    pub next_credit_id: Option<String>,
    pub options: Option<Vec<BridgeResetCreditOption>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeResetCreditOption {
    pub credit_id: String,
    pub label: String,
    pub description: String,
    pub available: i64,
    pub expires_at_ms: Option<i64>,
}

impl AgentHost {
    #[flutter_rust_bridge::frb(sync)]
    pub fn usage_period(&self, days: i64) -> Result<BridgeUsagePeriod, String> {
        current_period(u32::try_from(days).unwrap_or(1)).map(Mirror::mirror)
    }

    pub fn usage(
        &self,
        period: BridgeUsagePeriod,
        how: BridgeUsageRead,
    ) -> Result<BridgeUsageSummary, String> {
        run(self.host.usage(&period.mirror(), how.mirror())).map(Mirror::mirror)
    }

    pub fn usage_limits_of_host(&self, fresh: bool) -> Result<Vec<BridgeProviderLimits>, String> {
        run(self.host.usage_limits(fresh)).map(Mirror::mirror)
    }

    pub fn usage_prices(&self) -> Result<BridgeUsagePrices, String> {
        run(self.host.usage_prices()).map(Mirror::mirror)
    }

    pub fn set_usage_prices(&self, changes: BridgeUsagePriceChanges) -> Result<(), String> {
        run(self.host.set_usage_prices(&changes.changes()))
    }

    pub fn answer_usage_access(&self, instance: String, allowed: bool) -> Result<bool, String> {
        run(self
            .host
            .set_usage_access(&instance, allowed, UsageAnswer::First))
    }

    pub fn change_usage_access(&self, instance: String, allowed: bool) -> Result<(), String> {
        run(self
            .host
            .set_usage_access(&instance, allowed, UsageAnswer::Change))
        .map(drop)
    }

    pub fn use_reset_credit(
        &self,
        instance: String,
        credit_id: Option<String>,
        source: Option<String>,
    ) -> Result<BridgeResetCreditUse, String> {
        run(self
            .host
            .use_reset_credit(&instance, credit_id.as_deref(), source.as_deref()))
        .map(Mirror::mirror)
    }

    pub fn limit_sources(&self) -> Result<Vec<BridgeSavedLimitSource>, String> {
        run(self.host.limit_sources()).map(Mirror::mirror)
    }

    pub fn add_limit_source(
        &self,
        kind: BridgeLimitSourceKind,
        label: Option<String>,
        url: String,
        key: String,
    ) -> Result<(), String> {
        run(self.host.add_limit_source(&NewLimitSource {
            kind: kind.mirror(),
            label,
            url,
            key: Secret::from(key),
        }))
    }

    pub fn remove_limit_source(&self, id: String) -> Result<(), String> {
        run(self.host.remove_limit_source(&id))
    }
}
