use serde_json::json;

use super::fake_t3::{Fake, ok};
use crate::host::usage::{TokenSplit, UsagePoint, host_limits, read_limits, report, window};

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
            {"day": "2026-12-07", "provider": "claude", "model": "opus", "totals": totals(10, 20, 5, 65), "costUsd": 1.5, "cacheSavingsUsd": 0.25, "records": 3, "unpricedRecords": 0},
            {"day": "2026-12-08", "provider": "claude", "model": "opus", "totals": totals(0, 0, 0, 35), "costUsd": 0.5, "cacheSavingsUsd": 0.0, "records": 2, "unpricedRecords": 1},
            {"day": "2026-12-08", "provider": "codex", "model": "gpt", "totals": totals(0, 0, 0, 7), "costUsd": 0.0, "cacheSavingsUsd": 0.0, "records": 2, "unpricedRecords": 2},
        ],
        "sources": [
            {"status": "ok", "message": null, "distinctSessions": 4,
                "fingerprint": {"provider": "claude"}},
            {"status": "failed", "message": "Could not read the Codex folder.", "distinctSessions": 1,
                "fingerprint": {"provider": "codex"}},
        ],
        "pricing": {"status": "cached", "source": "LiteLLM", "fetchedAt": "2026-12-08T10:00:00.000Z", "knownModels": 900},
    })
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
    assert!(window(u32::MAX, NOW, "Pacific/Auckland").is_err());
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
    assert!(
        !report.providers[0].models[0].unpriced,
        "one priced record keeps the model priced, as in T3"
    );
    assert_eq!(report.providers[1].provider, "codex");
    assert_eq!(report.providers[1].total_tokens, 7);
    assert!(report.providers[1].models[0].unpriced);
    assert_eq!(report.problems, ["Could not read the Codex folder."]);
}

#[test]
fn a_summary_keeps_t3s_sessions_records_token_split_savings_daily_points_and_price_source() {
    let report = report(&summary());
    assert_eq!(report.sessions, 5);
    assert_eq!(report.providers[0].sessions, 4);
    assert_eq!((report.records, report.unpriced_records), (7, 3));
    assert_eq!(
        report.split,
        TokenSplit {
            uncached: 10,
            cached: 20,
            cache_creation: 5,
            output: 107,
        }
    );
    assert_eq!(report.cache_savings_usd, 0.25);
    assert_eq!(
        report.points,
        vec![
            UsagePoint {
                at: "2026-12-07".to_owned(),
                provider: "claude".to_owned(),
                cost_usd: 1.5,
                total_tokens: 100,
            },
            UsagePoint {
                at: "2026-12-08".to_owned(),
                provider: "claude".to_owned(),
                cost_usd: 0.5,
                total_tokens: 35,
            },
            UsagePoint {
                at: "2026-12-08".to_owned(),
                provider: "codex".to_owned(),
                cost_usd: 0.0,
                total_tokens: 7,
            },
        ]
    );
    assert_eq!(report.pricing_source.as_deref(), Some("LiteLLM"));
    assert_eq!(report.priced_at_ms, Some(1_796_724_000_000));
}

#[test]
fn the_host_lists_every_provider_that_reports_limits_with_how_much_of_each_window_is_left() {
    let config = json!({"providers": [
        {"instanceId": "claudeAgent", "displayName": "Claude", "usageLimits": {"windows": [
            {"label": "5-hour", "usedPercent": 40, "windowDurationMins": 300,
                "resetsAt": "2026-12-08T17:00:00.000Z"},
        ]}},
        {"instanceId": "codex", "displayName": "Codex", "usageLimits": null},
        {"instanceId": "cursor", "displayName": "Cursor",
            "usageLimits": {"windows": [], "unavailable": {"reason": "unsupported"}}},
    ]});
    let now = 1_796_724_000_000 + 4 * 3_600_000;
    let limits = host_limits(&config, now);
    assert_eq!(
        limits
            .iter()
            .map(|l| l.provider.as_str())
            .collect::<Vec<_>>(),
        ["Claude", "Cursor"]
    );
    let window = &limits[0].limits.windows[0];
    assert_eq!(window.remaining_percent, 60);
    assert_eq!(window.window_left_percent, Some(60));
    assert_eq!(
        limits[1].limits.notice.as_deref(),
        Some("This account has no subscription limits.")
    );
}

#[test]
fn a_provider_that_needs_usage_access_says_what_t3_says() {
    let config = json!({"providers": [
        {"instanceId": "antigravity", "displayName": "Antigravity", "usageLimits": {
            "checkedAt": "2026-12-08T10:00:00.000Z", "windows": [], "needsUsageAccess": true}},
    ]});
    let limits = host_limits(&config, NOW);
    assert_eq!(
        limits[0].limits.notice.as_deref(),
        Some("Allow usage access to show this agent's limits.")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_limits_are_refreshed_as_t3_refreshes_them_before_they_are_read() {
    let refreshes = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let seen = refreshes.clone();
    let fake = Fake::start(move |tag, _, id| match tag {
        "server.refreshProviders" => {
            seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            vec![ok(id, json!({}))]
        }
        "server.getConfig" => {
            let used = seen.load(std::sync::atomic::Ordering::SeqCst);
            vec![ok(id, json!({"providers": [
                {"instanceId": "claudeAgent", "displayName": "Claude", "usageLimits": {"windows": [
                    {"label": "5-hour", "usedPercent": used, "windowDurationMins": 300,
                        "resetsAt": "2026-12-08T17:00:00.000Z"},
                ]}},
            ]}))]
        }
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let client = fake.client().await;
    let first = read_limits(&client, false, NOW).await.unwrap();
    let second = read_limits(&client, true, NOW).await.unwrap();
    assert_eq!(first[0].limits.windows[0].remaining_percent, 99);
    assert_eq!(second[0].limits.windows[0].remaining_percent, 98);
    assert_eq!(
        fake.payloads("server.refreshProviders"),
        vec![
            json!({"limitsOnly": true, "fresh": false}),
            json!({"limitsOnly": true, "fresh": true}),
        ]
    );
}
