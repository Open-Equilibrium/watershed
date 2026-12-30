use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde_json::{Value, json};

use super::fake_t3::{Fake, fail, ok};
use super::until;
use crate::host::usage::{
    ModelAlias, ModelPrice, ResetCreditUse, UsageAccessRequest, UsageAnswer, UsagePeriod,
    UsagePriceChange, UsageRead, period, read, read_limits, read_prices, use_reset_credit,
    write_access, write_prices,
};

const NOW: u64 = 1_796_644_800_000;

#[test]
fn a_window_counts_days_in_the_clients_time_zone_as_t3_does() {
    let month = period(30, NOW, "Pacific/Auckland").unwrap();
    assert_eq!(
        (month.since_day.as_str(), month.until_day.as_str()),
        ("2026-11-09", "2026-12-08")
    );
    assert_eq!(month.since_time, None);
    let day = period(1, NOW, "Pacific/Auckland").unwrap();
    assert_eq!(day.since_day, "2026-12-07");
    assert_eq!(day.since_time.as_deref(), Some("2026-12-06T12:00:00.000Z"));
    assert!(period(u32::MAX, NOW, "Pacific/Auckland").is_err());
}

#[test]
fn a_plan_weighs_only_the_windows_it_scales() {
    let codex = |window| crate::plan_capacity("codex", window, "ChatGPT Pro 100 Subscription");
    assert_eq!(
        (codex("session"), codex("weekly"), codex("monthly")),
        (Some(5), Some(5), None)
    );
    let claude = |window, plan| crate::plan_capacity("claudeAgent", window, plan);
    assert_eq!(claude("session", "Max"), Some(5));
    assert_eq!(claude("weekly", "Max"), None);
    assert_eq!(claude("session", "Unheard of"), None);
}

fn summary_reply() -> Value {
    json!({
        "readAt": "2026-12-07T12:00:00.000Z",
        "buckets": [{
            "day": "2026-12-07", "hourStart": "2026-12-07T11:00:00.000Z", "provider": "codex",
            "model": "gpt", "sourcePath": "/home/.codex",
            "totals": {"uncachedInputTokens": 1, "cachedInputTokens": 2, "cacheCreationTokens": 3,
                "outputTokens": 4, "reasoningTokens": 5},
            "costUsd": 1.5, "cacheSavingsUsd": 0.25,
            "categoryCostUsd": {"input": 0.1, "cacheRead": 0.2, "cacheWrite": 0.3, "output": 0.4},
            "fastCostUsd": 0.5, "ultrafastCostUsd": 0.75, "speedPremiumUsd": 0.125,
            "records": 6, "unpricedRecords": 7, "unpricedTokens": 8,
        }],
        "sources": [{
            "fingerprint": {"hostId": "mac", "provider": "codex",
                "resolvedHomePath": "/home/.codex", "volumeId": "1:2"},
            "status": "partial", "malformedRecords": 2, "distinctSessions": 3,
            "message": "Some files could not be read.", "refreshing": true,
        }],
        "pricing": {"source": "LiteLLM", "fetchedAt": "2026-12-07T11:00:00.000Z"},
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_summary_keeps_what_t3_sends_and_is_asked_as_t3_asks() {
    let fake = Fake::start(|tag, input, id| match tag {
        "server.getConfig" => vec![ok(
            id,
            json!({
                "settings": {"usageModelFilter": {"exclude": [{"model": "free"}]}},
                "providers": [{"instanceId": "codex", "driver": "codex",
                    "auth": {"status": "authenticated", "subscriptionSharing": true}}],
            }),
        )],
        "server.getUsageSummary" => {
            let mut reply = summary_reply();
            reply["pricing"]["status"] = if input["maxStaleMs"].is_null() {
                json!("fresh")
            } else {
                json!("cached")
            };
            vec![ok(id, reply)]
        }
        "server.refreshUsageRates" => vec![fail(id, json!("offline"))],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let client = fake.client().await;
    let day = period(1, NOW, "UTC").unwrap();
    let first = read(&client, &day, UsageRead::Provisional).await.unwrap();
    assert!(first.chatgpt_sharing && first.access_requests.is_empty());
    assert_eq!(first.pricing_source.as_deref(), Some("LiteLLM"));
    let bucket = &first.buckets[0];
    assert_eq!(
        (
            bucket.split.cached,
            bucket.reasoning,
            bucket.unpriced_tokens
        ),
        (2, 5, Some(8))
    );
    assert_eq!(
        (
            bucket.fast_cost_usd,
            bucket.ultrafast_cost_usd,
            bucket.speed_premium_usd
        ),
        (0.5, 0.75, 0.125)
    );
    assert_eq!(bucket.category_cost.as_ref().unwrap().cache_write, 0.3);
    assert_eq!(bucket.source_path.as_deref(), Some("/home/.codex"));
    let source = &first.sources[0];
    assert_eq!(
        (
            source.host_id.as_str(),
            source.volume_id.as_str(),
            source.distinct_sessions
        ),
        ("mac", "1:2", 3)
    );
    assert!(source.refreshing && source.status == "partial");

    let cached = read(&client, &day, UsageRead::Complete).await.unwrap();
    assert!(fake.payloads("server.refreshUsageRates").is_empty());
    let month = period(30, NOW, "UTC").unwrap();
    let old = read(&client, &month, UsageRead::Refresh).await.unwrap();
    assert!(!first.prices_stale && cached.prices_stale && old.prices_stale);
    assert_eq!(old.priced_at_ms, Some(NOW - 3_600_000));
    assert_eq!(fake.payloads("server.refreshUsageRates").len(), 1);
    let asked = fake.payloads("server.getUsageSummary");
    let hourly = json!({
        "sinceDay": "2026-12-06", "untilDay": "2026-12-07", "timeZone": "UTC",
        "resolution": "hour", "sinceTime": "2026-12-06T12:00:00.000Z",
        "untilTime": "2026-12-07T12:00:00.000Z",
        "modelFilter": {"exclude": [{"model": "free"}]},
    });
    let with = |extra: Value| {
        let mut payload = hourly.clone();
        for (key, value) in extra.as_object().unwrap() {
            payload[key] = value.clone();
        }
        payload
    };
    assert_eq!(asked[0], with(json!({"provisional": true})));
    assert_eq!(
        asked[1],
        with(json!({"awaitRefresh": true, "maxStaleMs": 60000}))
    );
    assert_eq!(asked[2]["resolution"], "day");
    assert_eq!(asked[2]["awaitRefresh"], true);
    assert!(asked[2]["maxStaleMs"].is_null());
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
        assert!(!limits[0].limits.needs_access && limits[1].limits.needs_access);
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

#[tokio::test(flavor = "multi_thread")]
async fn limits_name_the_account_its_credits_and_link_without_logging_who_it_is() {
    let fake = Fake::start(|tag, _, id| match tag {
        "server.getConfig" => vec![ok(
            id,
            json!({"providers": [
                {"instanceId": "codex", "driver": "codex", "displayName": "Work Codex",
                 "enabled": true, "installed": true, "accentColor": "#112233",
                 "auth": {"status": "authenticated", "email": "person@example.com",
                     "label": "ChatGPT Plus Subscription", "workspaceId": "w1"},
                 "usageLimits": {"checkedAt": "2026-12-07T11:00:00.000Z",
                     "credentialFingerprint": "secret-print",
                     "externalUsage": {"label": "ChatGPT", "url": "https://chatgpt.com/u"},
                     "windows": [{"id": "primary", "kind": "session", "label": "5h",
                         "usedPercent": 12.5, "windowDurationMins": 300,
                         "resetsAt": "2000-01-01T00:00:00.000Z"}],
                     "resetCredits": {"availableCount": 2, "nextCreditId": "c1",
                         "nextExpiresAt": "2026-12-09T00:00:00.000Z",
                         "options": [{"creditId": "c2", "label": "Weekly reset",
                             "description": "Refills the week.", "availableCount": 1}]}}},
                {"instanceId": "off", "driver": "codex", "enabled": false,
                 "usageLimits": {"windows": []}},
                {"instanceId": "gone", "driver": "codex", "availability": "unavailable",
                 "usageLimits": {"windows": []}},
                {"instanceId": "none", "driver": "claudeAgent",
                 "usageLimits": {"windows": [], "unavailable": {"reason": "unsupported"}}},
            ]}),
        )],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let limits = read_limits(&fake.client().await, false, NOW).await.unwrap();
    assert_eq!(limits.len(), 2);
    let account = &limits[0].account;
    assert_eq!(account.driver, "codex");
    assert_eq!(account.name.as_deref(), Some("Work Codex"));
    assert_eq!(account.email.as_deref(), Some("person@example.com"));
    assert_eq!(account.plan.as_deref(), Some("ChatGPT Plus Subscription"));
    assert_eq!(
        account.external.as_ref().unwrap().url,
        "https://chatgpt.com/u"
    );
    let credits = account.reset_credits.as_ref().unwrap();
    assert_eq!(
        (credits.available, credits.next_credit_id.as_deref()),
        (2, Some("c1"))
    );
    assert_eq!(credits.options.as_ref().unwrap()[0].credit_id, "c2");
    let window = &limits[0].limits.windows[0];
    assert_eq!(
        (
            window.id.as_str(),
            window.kind.as_str(),
            window.used_percent
        ),
        ("primary", "session", 12.5)
    );
    assert_eq!(window.duration_mins, Some(300));
    assert!(window.window_end_ms.is_some() && window.resets_at_ms.is_none());
    assert!(limits[1].account.quiet && !limits[0].account.quiet);
    let logged = format!("{limits:?}");
    for private in ["person@example.com", "Work Codex", "secret-print", "w1\""] {
        assert!(!logged.contains(private), "{private} is logged: {logged}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn custom_prices_are_read_and_written_as_t3_patches_them_and_never_logged() {
    let fake = Fake::start(|tag, _, id| match tag {
        "server.getConfig" => vec![ok(
            id,
            json!({"settings": {
                "usagePriceOverrides": {"gpt": {"inputCostPerMillionTokens": 1.25,
                    "outputCostPerMillionTokens": 10, "cacheReadCostPerMillionTokens": 0}},
                "usageModelAliases": {"old": "gpt"},
            }}),
        )],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let client = fake.client().await;
    let prices = read_prices(&client).await.unwrap();
    let gpt = ModelPrice {
        model: "gpt".into(),
        input: 1.25,
        output: 10.0,
        cache_read: Some(0.0),
        cache_write: None,
    };
    assert_eq!(prices.models, std::slice::from_ref(&gpt));
    assert_eq!(
        prices.aliases,
        [ModelAlias {
            model: "old".into(),
            counted_as: "gpt".into()
        }]
    );
    assert!(!format!("{prices:?}").contains("1.25"));
    write_prices(
        &client,
        &[
            UsagePriceChange::Price(gpt),
            UsagePriceChange::RemovePrice("o3".into()),
            UsagePriceChange::Alias(ModelAlias {
                model: "a".into(),
                counted_as: "b".into(),
            }),
            UsagePriceChange::RemoveAlias("old".into()),
        ],
    )
    .await
    .unwrap();
    assert_eq!(
        fake.payloads("server.updateSettings"),
        [json!({"patch": {
            "usagePriceOverrides": {"gpt": {"inputCostPerMillionTokens": 1.25,
                "outputCostPerMillionTokens": 10.0, "cacheReadCostPerMillionTokens": 0.0},
                "o3": null},
            "usageModelAliases": {"a": "b", "old": null},
        }})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reset_credit_is_spent_once_and_a_lost_answer_is_not_sent_again() {
    let unanswered = AtomicU64::new(1);
    let fake = Fake::start(move |_, payload, id| match payload["creditId"].as_str() {
        Some("c2") => vec![ok(
            id,
            json!({"outcome": "reset", "warning": "Refresh later."}),
        )],
        Some("lost") if unanswered.swap(0, Ordering::SeqCst) == 1 => vec![],
        _ => vec![ok(id, json!({"outcome": "nothingToReset"}))],
    })
    .await;
    let client = fake.client().await;
    let used = use_reset_credit(&client, "codex", Some("c2"), None)
        .await
        .unwrap();
    assert_eq!(
        used,
        ResetCreditUse {
            outcome: "reset".into(),
            warning: Some("Refresh later.".into())
        }
    );
    assert_eq!(
        use_reset_credit(&client, "codex", None, None)
            .await
            .unwrap()
            .outcome,
        "nothingToReset"
    );
    let (lost, ()) = tokio::join!(
        use_reset_credit(&client, "codex", Some("lost"), None),
        async {
            fake.received("provider.consumeResetCredit", 3).await;
            fake.drop_connection();
        }
    );
    lost.unwrap_err();
    fake.accepted(2).await;
    until("the client reconnects".to_owned(), || client.connected()).await;
    use_reset_credit(&client, "codex", None, None)
        .await
        .unwrap();
    assert_eq!(
        fake.payloads("provider.consumeResetCredit"),
        [
            json!({"instanceId": "codex", "creditId": "c2"}),
            json!({"instanceId": "codex"}),
            json!({"instanceId": "codex", "creditId": "lost"}),
            json!({"instanceId": "codex"}),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn half_a_time_window_is_refused_rather_than_read_as_whole_days() {
    let fake = Fake::start(|tag, _, id| match tag {
        "server.getUsageSummary" => vec![ok(id, summary_reply())],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let client = fake.client().await;
    let day = period(1, NOW, "UTC").unwrap();
    for half in [
        UsagePeriod {
            since_time: None,
            ..day.clone()
        },
        UsagePeriod {
            until_time: None,
            ..day.clone()
        },
    ] {
        let refused = read(&client, &half, UsageRead::Provisional)
            .await
            .unwrap_err();
        assert!(refused.contains("both"), "{refused}");
    }
    assert!(fake.payloads("server.getUsageSummary").is_empty());
}

fn access_config(instances: Value) -> Value {
    json!({
        "settings": {"providerInstances": instances},
        "providers": [
            {"instanceId": "codex", "driver": "codex", "enabled": true},
            {"instanceId": "claude-work", "driver": "claudeAgent", "enabled": true,
             "displayName": "Claude work"},
            {"instanceId": "opencode", "driver": "opencode", "enabled": true},
            {"instanceId": "off", "driver": "codex", "enabled": false},
        ],
    })
}

fn asking_reply() -> Value {
    let mut reply = summary_reply();
    reply["accessRequests"] = json!(["codex", "claude-work", "opencode", "off", "gone"].map(
        |instance| json!({
            "instanceId": instance, "driver": "codex", "provider": "codex",
            "paths": ["/home/person/.codex/sessions"],
        })
    ));
    reply
}

#[tokio::test(flavor = "multi_thread")]
async fn only_agents_nobody_has_answered_for_since_the_scan_began_are_asked_about() {
    let scanned = AtomicBool::new(false);
    let fake = Fake::start(move |tag, _, id| match tag {
        "server.getUsageSummary" => {
            scanned.store(true, Ordering::SeqCst);
            vec![ok(id, asking_reply())]
        }
        "server.getConfig" => {
            let mut opencode = json!({"driver": "opencode"});
            if scanned.load(Ordering::SeqCst) {
                opencode["usageAccess"] = json!("denied");
            }
            vec![ok(
                id,
                access_config(json!({
                    "claude-work": {"driver": "claudeAgent"}, "opencode": opencode,
                })),
            )]
        }
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let day = period(1, NOW, "UTC").unwrap();
    let summary = read(&fake.client().await, &day, UsageRead::Provisional)
        .await
        .unwrap();
    let asked = |instance: &str, driver: &str, name: Option<&str>| UsageAccessRequest {
        instance: instance.into(),
        driver: driver.into(),
        name: name.map(str::to_owned),
    };
    assert_eq!(summary.access_problem, None);
    assert_eq!(
        summary.access_requests,
        [
            asked("codex", "codex", None),
            asked("claude-work", "claudeAgent", Some("Claude work")),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn usage_already_read_survives_a_failed_check_of_who_answered() {
    let scanned = AtomicBool::new(false);
    let fake = Fake::start(move |tag, _, id| match tag {
        "server.getUsageSummary" => {
            scanned.store(true, Ordering::SeqCst);
            vec![ok(id, asking_reply())]
        }
        "server.getConfig" if scanned.load(Ordering::SeqCst) => {
            vec![fail(id, json!({"message": "settings are busy"}))]
        }
        _ => vec![ok(id, access_config(json!({})))],
    })
    .await;
    let day = period(1, NOW, "UTC").unwrap();
    let summary = read(&fake.client().await, &day, UsageRead::Provisional)
        .await
        .unwrap();
    assert_eq!((summary.buckets.len(), summary.sources.len()), (1, 1));
    assert!(summary.access_requests.is_empty());
    let problem = summary.access_problem.unwrap();
    assert!(problem.contains("settings are busy"), "{problem}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_question_never_replaces_an_answer_that_is_already_stored() {
    let fake = Fake::start(|_, _, id| {
        vec![ok(
            id,
            access_config(json!({
                "claude-work": {"driver": "claudeAgent", "usageAccess": "denied"},
                "codex": {"driver": "codex"},
            })),
        )]
    })
    .await;
    let client = fake.client().await;
    let answer = async |instance: &str, how| write_access(&client, instance, true, how).await;
    assert!(!answer("claude-work", UsageAnswer::First).await.unwrap());
    assert!(fake.payloads("server.updateSettings").is_empty());
    assert!(answer("codex", UsageAnswer::First).await.unwrap());
    assert!(answer("claude-work", UsageAnswer::Change).await.unwrap());
    let written = fake.payloads("server.updateSettings");
    let instances: Vec<_> = written
        .iter()
        .map(|sent| &sent["providerInstanceMutation"]["instanceId"])
        .collect();
    assert_eq!(instances, ["codex", "claude-work"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_keeps_the_rest_of_its_instance_and_never_revives_a_removed_one() {
    let fake = Fake::start(|_, _, id| {
        vec![ok(
            id,
            json!({
                "settings": {"providerInstances": {"claudeAgent": {"driver": "claudeAgent",
                    "enabled": false, "usageAccess": "allowed",
                    "environment": [{"name": "KEY", "value": "", "sensitive": true,
                        "valueRedacted": true}],
                    "config": {"homePath": "/m/claude"}}}},
                "providers": [{"instanceId": "codex", "driver": "codex"}],
            }),
        )]
    })
    .await;
    let client = fake.client().await;
    write_access(&client, "claudeAgent", false, UsageAnswer::Change)
        .await
        .unwrap();
    write_access(&client, "codex", true, UsageAnswer::Change)
        .await
        .unwrap();
    let refused = write_access(&client, "gone", true, UsageAnswer::Change)
        .await
        .unwrap_err();
    assert!(refused.contains("gone"), "{refused}");
    let upsert = |instance: &str, value: Value| {
        json!({"patch": {}, "providerInstanceMutation": {
            "operation": "upsert", "instanceId": instance, "instance": value}})
    };
    assert_eq!(
        fake.payloads("server.updateSettings"),
        [
            upsert(
                "claudeAgent",
                json!({"driver": "claudeAgent", "enabled": false, "usageAccess": "denied",
                    "environment": [{"name": "KEY", "value": "", "sensitive": true,
                        "valueRedacted": true}],
                    "config": {"homePath": "/m/claude"}})
            ),
            upsert(
                "codex",
                json!({"driver": "codex", "usageAccess": "allowed"})
            ),
        ]
    );
}
