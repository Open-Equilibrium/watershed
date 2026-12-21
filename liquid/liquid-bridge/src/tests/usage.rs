use meta_harness_core::{TokenSplit, UsageModel, UsagePoint, UsageProvider, UsageReport};

use crate::api::usage::BridgeUsageReport;
use crate::mirror::Mirror;

#[test]
fn a_usage_report_crosses_with_its_counts_and_its_names_with_hidden_characters_written_out() {
    let split = TokenSplit {
        uncached: 10,
        cached: 20,
        cache_creation: 5,
        output: 100,
    };
    let report: BridgeUsageReport = Mirror::mirror(UsageReport {
        cost_usd: 2.5,
        total_tokens: 135,
        providers: vec![UsageProvider {
            provider: "claude\u{200b}".to_owned(),
            cost_usd: 2.0,
            total_tokens: 120,
            models: vec![UsageModel {
                model: "opus\u{202e}".to_owned(),
                cost_usd: 1.5,
                total_tokens: 100,
                unpriced: true,
                records: 3,
                unpriced_records: 3,
                split: split.clone(),
            }],
            sessions: 2,
        }],
        problems: vec!["Could not read\u{202e} the Codex folder.".to_owned()],
        sessions: 2,
        records: 3,
        unpriced_records: 3,
        split,
        cache_savings_usd: 0.25,
        points: vec![UsagePoint {
            at: "2026-12-08".to_owned(),
            provider: "claude\u{200b}".to_owned(),
            cost_usd: 1.0,
            total_tokens: 50,
        }],
        pricing_source: Some("LiteLLM".to_owned()),
        priced_at_ms: Some(1_000),
    });
    let provider = &report.providers[0];
    let model = &provider.models[0];
    let point = &report.points[0];
    assert_eq!(
        [
            (report.cost_usd, report.total_tokens),
            (provider.cost_usd, provider.total_tokens),
            (model.cost_usd, model.total_tokens),
            (point.cost_usd, point.total_tokens),
        ],
        [(2.5, 135), (2.0, 120), (1.5, 100), (1.0, 50)]
    );
    assert_eq!(provider.provider, "claude<U+200B>");
    assert_eq!(model.model, "opus<U+202E>");
    assert_eq!(model.split.cached, 20);
    assert_eq!(point.provider, "claude<U+200B>");
    assert_eq!(
        report.problems,
        ["Could not read<U+202E> the Codex folder."]
    );
    assert_eq!((report.sessions, report.unpriced_records), (2, 3));
    assert_eq!(report.priced_at_ms, Some(1_000));
}
