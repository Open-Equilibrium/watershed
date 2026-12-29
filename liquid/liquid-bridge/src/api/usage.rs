use std::fmt;

use meta_harness_core::{
    LimitSource, LimitSourceKind, LimitsAccount, ModelAlias, ModelPrice, NAMED_WINDOWS,
    NewLimitSource, PROVIDERS, ResetCreditUse, SavedLimitSource, Secret, UsageAnswer, UsageBucket,
    UsagePeriod, UsagePriceChange, UsagePrices, UsageRead, current_period,
};

use crate::api::details::BridgeUsageLimits;
use crate::api::session::{AgentHost, run};
use crate::mirror::Mirror;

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

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsageSummary {
    pub read_at_ms: i64,
    pub buckets: Vec<UsageBucket>,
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
pub struct BridgeUsagePriceChanges {
    pub prices: Vec<ModelPrice>,
    pub removed_prices: Vec<String>,
    pub aliases: Vec<ModelAlias>,
    pub removed_aliases: Vec<String>,
}

impl BridgeUsagePriceChanges {
    pub(crate) fn changes(self) -> Vec<UsagePriceChange> {
        let prices = self.prices.into_iter().map(UsagePriceChange::Price);
        let aliases = self.aliases.into_iter().map(UsagePriceChange::Alias);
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

#[derive(Clone, PartialEq)]
pub struct BridgeProviderLimits {
    pub provider: String,
    pub limits: BridgeUsageLimits,
    pub account: Option<LimitsAccount>,
    pub source: Option<LimitSource>,
}

impl fmt::Debug for BridgeProviderLimits {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("BridgeProviderLimits")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl AgentHost {
    #[flutter_rust_bridge::frb(sync)]
    pub fn usage_period(&self, days: i64) -> Result<UsagePeriod, String> {
        current_period(u32::try_from(days).unwrap_or(1))
    }

    pub fn usage(&self, period: UsagePeriod, how: UsageRead) -> Result<BridgeUsageSummary, String> {
        run(self.host.usage(&period, how)).map(Mirror::mirror)
    }

    pub fn usage_limits_of_host(&self, fresh: bool) -> Result<Vec<BridgeProviderLimits>, String> {
        run(self.host.usage_limits(fresh)).map(Mirror::mirror)
    }

    pub fn usage_prices(&self) -> Result<UsagePrices, String> {
        run(self.host.usage_prices())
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
    ) -> Result<ResetCreditUse, String> {
        run(self
            .host
            .use_reset_credit(&instance, credit_id.as_deref(), source.as_deref()))
    }

    pub fn limit_sources(&self) -> Result<Vec<SavedLimitSource>, String> {
        run(self.host.limit_sources())
    }

    pub fn add_limit_source(
        &self,
        kind: LimitSourceKind,
        label: Option<String>,
        url: String,
        key: String,
    ) -> Result<(), String> {
        run(self.host.add_limit_source(&NewLimitSource {
            kind,
            label,
            url,
            key: Secret::from(key),
        }))
    }

    pub fn remove_limit_source(&self, id: String) -> Result<(), String> {
        run(self.host.remove_limit_source(&id))
    }
}
