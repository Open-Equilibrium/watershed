use meta_harness_core::{UsageModel, UsageProvider, UsageReport};

use crate::api::usage::{BridgeUsageModel, BridgeUsageProvider, BridgeUsageReport, usage_report};

#[test]
fn a_usage_report_crosses_with_its_counts_and_its_names_with_hidden_characters_written_out() {
    let report = usage_report(UsageReport {
        cost_usd: 2.5,
        total_tokens: 135,
        providers: vec![UsageProvider {
            provider: "claude\u{200b}".to_owned(),
            cost_usd: 2.5,
            total_tokens: 135,
            models: vec![UsageModel {
                model: "opus\u{202e}".to_owned(),
                cost_usd: 2.5,
                total_tokens: 135,
                unpriced: true,
            }],
        }],
        problems: vec!["Could not read the Codex folder.".to_owned()],
    });
    assert_eq!(
        report,
        BridgeUsageReport {
            cost_usd: 2.5,
            total_tokens: 135,
            providers: vec![BridgeUsageProvider {
                provider: "claude<U+200B>".to_owned(),
                cost_usd: 2.5,
                total_tokens: 135,
                models: vec![BridgeUsageModel {
                    model: "opus<U+202E>".to_owned(),
                    cost_usd: 2.5,
                    total_tokens: 135,
                    unpriced: true,
                }],
            }],
            problems: vec!["Could not read the Codex folder.".to_owned()],
        }
    );
}
