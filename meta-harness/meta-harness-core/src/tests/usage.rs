use serde_json::json;

use super::fake_t3::{Fake, ok};
use crate::host::usage::{read, report, window};

const NOW: u64 = 1_796_644_800_000;

fn totals(uncached: u64, cached: u64, creation: u64, output: u64) -> serde_json::Value {
    json!({
        "uncachedInputTokens": uncached,
        "cachedInputTokens": cached,
        "cacheCreationTokens": creation,
        "outputTokens": output,
        "reasoningTokens": 0,
    })
}

fn summary() -> serde_json::Value {
    json!({
        "buckets": [
            {"provider": "claude", "model": "opus", "totals": totals(10, 20, 5, 65), "costUsd": 1.5, "unpricedRecords": 0},
            {"provider": "claude", "model": "opus", "totals": totals(0, 0, 0, 35), "costUsd": 0.5, "unpricedRecords": 0},
            {"provider": "codex", "model": "gpt", "totals": totals(0, 0, 0, 7), "costUsd": 0.0, "unpricedRecords": 2},
        ],
        "sources": [
            {"status": "ok", "message": null},
            {"status": "failed", "message": "Could not read the Codex folder."},
        ],
    })
}

#[test]
fn a_window_covers_whole_days_or_the_last_24_hours_by_hour_in_the_given_zone() {
    let month = window(30, NOW, "UTC").unwrap();
    assert_eq!(month["sinceDay"], "2026-11-08");
    assert_eq!(month["untilDay"], "2026-12-07");
    assert_eq!(month["timeZone"], "UTC");
    assert_eq!(month["resolution"], "day");

    let day = window(1, NOW, "UTC").unwrap();
    assert_eq!(day["sinceDay"], "2026-12-06");
    assert_eq!(day["untilDay"], "2026-12-07");
    assert_eq!(day["resolution"], "hour");
    assert_eq!(day["sinceTime"], "2026-12-06T12:00:00.000Z");
    assert_eq!(day["untilTime"], "2026-12-07T12:00:00.000Z");
}

#[test]
fn a_window_counts_days_in_the_clients_time_zone_as_t3_does() {
    let month = window(30, NOW, "Pacific/Auckland").unwrap();
    assert_eq!(month["timeZone"], "Pacific/Auckland");
    assert_eq!(month["sinceDay"], "2026-11-09");
    assert_eq!(month["untilDay"], "2026-12-08");

    let day = window(1, NOW, "Pacific/Auckland").unwrap();
    assert_eq!(day["sinceDay"], "2026-12-07");
    assert_eq!(day["untilDay"], "2026-12-08");
    assert_eq!(day["sinceTime"], "2026-12-06T12:00:00.000Z");
}

#[test]
fn a_window_in_an_unknown_zone_is_refused() {
    assert!(window(30, NOW, "Not/AZone").is_err());
}

#[test]
fn a_summary_adds_each_provider_and_model_with_its_tokens_and_cost_and_names_failed_sources() {
    let report = report(&summary());
    assert_eq!(report.cost_usd, 2.0);
    assert_eq!(report.total_tokens, 142);
    assert_eq!(report.providers.len(), 2);
    assert_eq!(report.providers[0].provider, "claude");
    assert_eq!(report.providers[0].cost_usd, 2.0);
    assert_eq!(report.providers[0].total_tokens, 135);
    assert_eq!(report.providers[0].models[0].model, "opus");
    assert!(!report.providers[0].models[0].unpriced);
    assert_eq!(report.providers[1].provider, "codex");
    assert_eq!(report.providers[1].total_tokens, 7);
    assert!(report.providers[1].models[0].unpriced);
    assert_eq!(report.problems, ["Could not read the Codex folder."]);
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_usage_asks_t3_for_the_window_and_reports_its_summary() {
    let fake = Fake::start(|tag, _, id| match tag {
        "server.getUsageSummary" => vec![ok(id, summary())],
        other => panic!("the usage page asked T3 for {other}"),
    })
    .await;
    let client =
        crate::t3::Client::connect(&fake.origin, || Box::pin(async { Ok("token".to_owned()) }))
            .await
            .unwrap();
    let report = read(&client, 30, NOW, "Pacific/Auckland").await.unwrap();
    assert_eq!(report.cost_usd, 2.0);
    assert_eq!(
        fake.payloads("server.getUsageSummary"),
        vec![window(30, NOW, "Pacific/Auckland").unwrap()]
    );
}
