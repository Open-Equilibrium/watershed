use meta_harness_core::{UsageModel, UsageProvider, UsageReport, local_time_zone, visible_name};

use crate::api::session::{AgentHost, run};

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsageReport {
    pub cost_usd: f64,
    pub total_tokens: i64,
    pub providers: Vec<BridgeUsageProvider>,
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsageProvider {
    pub provider: String,
    pub cost_usd: f64,
    pub total_tokens: i64,
    pub models: Vec<BridgeUsageModel>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsageModel {
    pub model: String,
    pub cost_usd: f64,
    pub total_tokens: i64,
    pub unpriced: bool,
}

impl AgentHost {
    pub fn usage(&self, days: i64) -> Result<BridgeUsageReport, String> {
        let days = u32::try_from(days).unwrap_or(1);
        Ok(usage_report(run(self
            .host
            .usage(days, &local_time_zone()))?))
    }
}

pub(crate) fn usage_report(report: UsageReport) -> BridgeUsageReport {
    BridgeUsageReport {
        cost_usd: report.cost_usd,
        total_tokens: tokens(report.total_tokens),
        providers: report.providers.into_iter().map(usage_provider).collect(),
        problems: report.problems,
    }
}

fn usage_provider(provider: UsageProvider) -> BridgeUsageProvider {
    BridgeUsageProvider {
        provider: visible_name(&provider.provider),
        cost_usd: provider.cost_usd,
        total_tokens: tokens(provider.total_tokens),
        models: provider.models.into_iter().map(usage_model).collect(),
    }
}

fn usage_model(model: UsageModel) -> BridgeUsageModel {
    BridgeUsageModel {
        model: visible_name(&model.model),
        cost_usd: model.cost_usd,
        total_tokens: tokens(model.total_tokens),
        unpriced: model.unpriced,
    }
}

fn tokens(count: u64) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}
