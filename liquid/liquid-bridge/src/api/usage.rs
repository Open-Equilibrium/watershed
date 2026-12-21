use meta_harness_core::local_time_zone;

use crate::api::details::BridgeUsageLimits;
use crate::api::session::{AgentHost, run};
use crate::mirror::Mirror;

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
        run(self.host.usage(days, &local_time_zone())).map(Mirror::mirror)
    }

    pub fn usage_limits_of_host(&self, fresh: bool) -> Result<Vec<BridgeProviderLimits>, String> {
        run(self.host.usage_limits(fresh)).map(Mirror::mirror)
    }
}
