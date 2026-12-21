use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::json;

use super::fake_t3::{Fake, ok};
use crate::host::usage::{TokenSplit, read_limits, report, window};

const NOW: u64 = 1_796_644_800_000;

#[test]
fn a_window_counts_days_in_the_clients_time_zone_as_t3_does() {
    let month = window(30, NOW, "Pacific/Auckland").unwrap();
    assert_eq!(
        (&month["sinceDay"], &month["untilDay"]),
        (&json!("2026-11-09"), &json!("2026-12-08"))
    );
    let day = window(1, NOW, "Pacific/Auckland").unwrap();
    assert_eq!(day["sinceDay"], "2026-12-07");
    assert_eq!(day["sinceTime"], "2026-12-06T12:00:00.000Z");
    assert!(window(u32::MAX, NOW, "Pacific/Auckland").is_err());
}

#[test]
fn a_summary_adds_each_provider_model_and_day_and_names_failed_sources() {
    let totals = |output: u64| json!({"uncachedInputTokens": 10, "outputTokens": output});
    let bucket =
        |day: &str, provider: &str, output: u64, cost: f64, records: u64, unpriced: u64| {
            json!({"day": day, "provider": provider, "model": provider, "totals": totals(output),
            "costUsd": cost, "records": records, "unpricedRecords": unpriced})
        };
    let report = report(&json!({
        "buckets": [
            bucket("2026-12-07", "claude", 90, 1.5, 3, 0),
            bucket("2026-12-08", "claude", 25, 0.5, 2, 1),
            bucket("2026-12-08", "codex", 0, 0.0, 2, 2),
        ],
        "sources": [
            {"status": "ok", "distinctSessions": 4, "fingerprint": {"provider": "claude"}},
            {"status": "failed", "message": "Could not read the Codex folder.",
                "distinctSessions": 1, "fingerprint": {"provider": "codex"}},
        ],
    }));
    assert_eq!(
        (report.cost_usd, report.total_tokens, report.sessions),
        (2.0, 145, 5)
    );
    let claude = &report.providers[0];
    assert_eq!((claude.total_tokens, claude.sessions), (135, 4));
    assert!(!claude.models[0].unpriced && report.providers[1].models[0].unpriced);
    let split = TokenSplit {
        uncached: 30,
        cached: 0,
        cache_creation: 0,
        output: 115,
    };
    assert_eq!(report.split, split);
    let points: Vec<_> = report
        .points
        .iter()
        .map(|p| (p.at.as_str(), p.total_tokens))
        .collect();
    assert_eq!(
        points,
        [("2026-12-07", 100), ("2026-12-08", 35), ("2026-12-08", 10)]
    );
    assert_eq!(report.problems, ["Could not read the Codex folder."]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_limits_are_refreshed_before_they_are_read_and_name_missing_usage_access() {
    let refreshes = Arc::new(AtomicU64::new(0));
    let fake = Fake::start(move |tag, _, id| {
        let used = refreshes.fetch_add(u64::from(tag == "server.refreshProviders"), Ordering::SeqCst);
        vec![ok(id, json!({"providers": [
            {"instanceId": "claudeAgent", "displayName": "Claude", "usageLimits": {"windows": [
                {"label": "5-hour", "usedPercent": used, "windowDurationMins": 300,
                    "resetsAt": "2026-12-08T17:00:00.000Z"}]}},
            {"instanceId": "codex", "displayName": "Codex", "usageLimits": null},
            {"instanceId": "antigravity", "displayName": "Antigravity", "usageLimits": {
                "checkedAt": "2026-12-08T10:00:00.000Z", "windows": [], "needsUsageAccess": true}},
        ]}))]
    })
    .await;
    let client = fake.client().await;
    for (fresh, remaining) in [(false, 99), (true, 98)] {
        let limits = read_limits(&client, fresh, NOW).await.unwrap();
        assert_eq!(limits.len(), 2);
        assert_eq!(limits[0].limits.windows[0].remaining_percent, remaining);
        assert_eq!(
            limits[1].limits.notice.as_deref(),
            Some("Allow usage access to show this agent's limits.")
        );
    }
    assert_eq!(
        fake.payloads("server.refreshProviders"),
        [false, true].map(|fresh| json!({"limitsOnly": true, "fresh": fresh}))
    );
}
