use meta_harness_core::{
    ProviderLimits, TokenSplit, UsageModel, UsagePoint, UsageProvider, UsageReport,
    local_time_zone, visible, visible_name,
};

use crate::api::details::BridgeUsageLimits;
use crate::api::session::{AgentHost, run};
use crate::convert;

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsageReport {
    pub cost_usd: f64,
    pub total_tokens: i64,
    pub providers: Vec<BridgeUsageProvider>,
    pub problems: Vec<String>,
    pub sessions: i64,
    pub records: i64,
    pub unpriced_records: i64,
    pub split: BridgeTokenSplit,
    pub cache_savings_usd: f64,
    pub points: Vec<BridgeUsagePoint>,
    pub pricing_source: Option<String>,
    pub priced_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTokenSplit {
    pub uncached: i64,
    pub cached: i64,
    pub cache_creation: i64,
    pub output: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsagePoint {
    pub at: String,
    pub provider: String,
    pub cost_usd: f64,
    pub total_tokens: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProviderLimits {
    pub provider: String,
    pub limits: BridgeUsageLimits,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsageProvider {
    pub provider: String,
    pub cost_usd: f64,
    pub total_tokens: i64,
    pub models: Vec<BridgeUsageModel>,
    pub sessions: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsageModel {
    pub model: String,
    pub cost_usd: f64,
    pub total_tokens: i64,
    pub unpriced: bool,
    pub records: i64,
    pub unpriced_records: i64,
    pub split: BridgeTokenSplit,
}

impl AgentHost {
    pub fn usage(&self, days: i64) -> Result<BridgeUsageReport, String> {
        let days = u32::try_from(days).unwrap_or(1);
        Ok(usage_report(run(self
            .host
            .usage(days, &local_time_zone()))?))
    }

    pub fn usage_limits_of_host(&self, fresh: bool) -> Result<Vec<BridgeProviderLimits>, String> {
        Ok(run(self.host.usage_limits(fresh))?
            .into_iter()
            .map(provider_limits)
            .collect())
    }
}

fn provider_limits(limits: ProviderLimits) -> BridgeProviderLimits {
    BridgeProviderLimits {
        provider: visible_name(&limits.provider),
        limits: convert::usage_limits(limits.limits),
    }
}

fn split(split: TokenSplit) -> BridgeTokenSplit {
    BridgeTokenSplit {
        uncached: tokens(split.uncached),
        cached: tokens(split.cached),
        cache_creation: tokens(split.cache_creation),
        output: tokens(split.output),
    }
}

fn point(point: UsagePoint) -> BridgeUsagePoint {
    BridgeUsagePoint {
        at: point.at,
        provider: visible_name(&point.provider),
        cost_usd: point.cost_usd,
        total_tokens: tokens(point.total_tokens),
    }
}

pub(crate) fn usage_report(report: UsageReport) -> BridgeUsageReport {
    BridgeUsageReport {
        cost_usd: report.cost_usd,
        total_tokens: tokens(report.total_tokens),
        providers: report.providers.into_iter().map(usage_provider).collect(),
        problems: report
            .problems
            .iter()
            .map(|problem| visible(problem))
            .collect(),
        sessions: tokens(report.sessions),
        records: tokens(report.records),
        unpriced_records: tokens(report.unpriced_records),
        split: split(report.split),
        cache_savings_usd: report.cache_savings_usd,
        points: report.points.into_iter().map(point).collect(),
        pricing_source: report.pricing_source.as_deref().map(visible_name),
        priced_at_ms: report.priced_at_ms.map(tokens),
    }
}

fn usage_provider(provider: UsageProvider) -> BridgeUsageProvider {
    BridgeUsageProvider {
        provider: visible_name(&provider.provider),
        cost_usd: provider.cost_usd,
        total_tokens: tokens(provider.total_tokens),
        models: provider.models.into_iter().map(usage_model).collect(),
        sessions: tokens(provider.sessions),
    }
}

fn usage_model(model: UsageModel) -> BridgeUsageModel {
    BridgeUsageModel {
        model: visible_name(&model.model),
        cost_usd: model.cost_usd,
        total_tokens: tokens(model.total_tokens),
        unpriced: model.unpriced,
        records: tokens(model.records),
        unpriced_records: tokens(model.unpriced_records),
        split: split(model.split),
    }
}

fn tokens(count: u64) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}
