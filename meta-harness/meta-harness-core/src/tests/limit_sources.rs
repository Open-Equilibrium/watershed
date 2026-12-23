use std::sync::Mutex;

use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, fail, ok};
use crate::host::limit_sources::{LimitSourceKind, NewLimitSource, add, remove, saved};
use crate::host::usage::{ProviderLimits, read_limits, use_reset_credit};
use crate::t3::iso;

const NOW: u64 = 1_796_644_800_000;

fn hub(url: &str, key: &str) -> NewLimitSource {
    NewLimitSource {
        kind: LimitSourceKind::CliProxy,
        label: Some(" Team hub ".into()),
        url: url.into(),
        key: key.to_owned().into(),
    }
}

fn windows(used: u32) -> serde_json::Value {
    json!([{"id": "primary", "kind": "session", "label": "5h", "usedPercent": used,
        "windowDurationMins": 300, "resetsAt": iso(NOW + 60_000)}])
}

fn own() -> Value {
    json!({"instanceId": "codex", "driver": "codex", "displayName": "Codex", "enabled": true,
        "installed": true, "usageLimits": {"checkedAt": iso(NOW), "windows": windows(10)}})
}

fn assert_own(entry: &ProviderLimits) {
    assert_eq!(
        (entry.provider.as_str(), entry.source.is_none()),
        ("Codex", true)
    );
    assert_eq!(entry.limits.windows[0].remaining_percent, 90);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hosts_own_limits_stay_when_its_usage_limit_sources_do_not_answer() {
    let fake = Fake::start(|tag, _, id| match tag {
        "server.getConfig" => vec![ok(
            id,
            json!({"providers": [own()], "settings": {"usageLimitSources": {
                "hub": {"kind": "cliproxy", "url": "https://hub.example:1/v0", "enabled": true},
                "off": {"kind": "cliproxy", "url": "https://off", "enabled": false},
                "quota": {"kind": "http", "label": "Quota", "url": "https://q", "enabled": true}}}}),
        )],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let mut limits = read_limits(&fake.client().await, true, NOW).await.unwrap();
    assert_own(&limits.remove(0));
    let shown: Vec<_> = limits
        .iter()
        .map(|entry| {
            let source = entry.source.as_ref().unwrap();
            assert!(source.failed && source.account.is_none());
            (
                source.id.as_str(),
                source.kind,
                entry.provider.as_str(),
                entry.limits.notice.as_deref(),
            )
        })
        .collect();
    let notice = Some("T3 did not answer with its usage providers.");
    assert_eq!(
        shown,
        [
            ("hub", LimitSourceKind::CliProxy, "hub.example:1", notice),
            ("quota", LimitSourceKind::Http, "Quota", notice),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_accounts_of_usage_limit_sources_follow_the_hosts_own_with_what_went_wrong() {
    let fake = Fake::start(|tag, _, id| match tag {
        "server.getConfig" => vec![ok(
            id,
            json!({"providers": [own()], "settings": {"usageLimitSources": {
                "hub": {"kind": "cliproxy", "url": "https://hub", "enabled": true}}}}),
        )],
        "subscribeServerConfig" => vec![
            chunk(id, vec![json!({"type": "snapshot", "config": {}})]),
            chunk(
                id,
                vec![
                    json!({"type": "usageLimitSourcesUpdated", "payload": {"sources": [
                        {"id": "hub", "kind": "cliproxy", "label": "Team hub",
                         "origin": "https://hub", "endpoint": "https://hub/v1", "accounts": [
                            {"id": "codex-1.JSON", "driver": "codex", "email": "person@example.com",
                             "plan": "Pro", "workspaceId": "w1", "models": ["gpt-6"],
                             "usageLimits": {"checkedAt": iso(NOW), "windows": windows(40),
                                 "resetCredits": {"availableCount": 1, "nextCreditId": "c1"}}},
                            {"id": "claude.json", "driver": "claudeAgent", "usageLimits": {
                                "windows": [], "unavailable": {"reason": "probeFailed"}}},
                            {"id": "grok.json", "driver": "grok", "usageLimits": {
                                "windows": [], "unavailable": {"reason": "unsupported"}}}]},
                        {"id": "quota", "kind": "http", "label": "Quota", "checkedAt": iso(NOW),
                         "accounts": [], "quotaAccounts": [
                            {"id": "a", "label": "Research", "providerInstanceId": "codex", "windows": windows(25)}]},
                        {"id": "down", "kind": "http", "label": "Down", "accounts": [],
                         "error": "Could not read the HTTP quota source."},
                        {"id": "empty", "kind": "cliproxy", "label": "Empty", "accounts": [],
                         "unreadProviders": ["gemini", "qwen"]},
                        {"id": "none", "kind": "cliproxy", "label": "None", "accounts": []},
                    ]}}),
                ],
            ),
        ],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let mut limits = read_limits(&fake.client().await, true, NOW).await.unwrap();
    assert_own(&limits.remove(0));
    let shown: Vec<_> = limits
        .iter()
        .map(|entry| {
            let source = entry.source.as_ref().unwrap();
            (
                source.id.as_str(),
                source.account.as_deref(),
                entry.provider.as_str(),
                entry.limits.notice.as_deref(),
                entry.account.quiet,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                "hub",
                Some("codex-1.JSON"),
                "person@example.com",
                None,
                true
            ),
            (
                "hub",
                Some("claude.json"),
                "claude",
                Some("Could not read limits."),
                false
            ),
            (
                "hub",
                Some("grok.json"),
                "grok",
                Some("This account has no subscription limits."),
                true
            ),
            ("quota", Some("a"), "Research", None, true),
            (
                "down",
                None,
                "Down",
                Some("Could not read the HTTP quota source."),
                false
            ),
            (
                "empty",
                None,
                "Empty",
                Some("No Codex, Claude, or Grok accounts. Skipped gemini, qwen."),
                false
            ),
            ("none", None, "None", Some("No accounts reported."), false),
        ]
    );
    let failed: Vec<_> = limits
        .iter()
        .filter_map(|entry| entry.source.as_ref())
        .filter(|source| source.failed)
        .map(|source| source.id.as_str())
        .collect();
    assert_eq!(failed, ["down"]);
    let codex = &limits[0];
    assert_eq!(codex.limits.windows[0].remaining_percent, 60);
    assert_eq!(codex.account.driver, "codex");
    assert_eq!(codex.account.workspace_id.as_deref(), Some("w1"));
    let credits = codex.account.reset_credits.as_ref().unwrap();
    assert_eq!(credits.next_credit_id.as_deref(), Some("c1"));
    let source = codex.source.as_ref().unwrap();
    assert_eq!(source.origin.as_deref(), Some("https://hub"));
    assert_eq!(source.models.as_deref(), Some(&["gpt-6".to_owned()][..]));
    assert_eq!(
        limits[3].source.as_ref().unwrap().kind,
        LimitSourceKind::Http
    );
    assert_eq!(
        limits[3].source.as_ref().unwrap().instance.as_deref(),
        Some("codex")
    );
    assert!(!format!("{limits:?}").contains("person@example.com"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_without_usage_limit_sources_opens_no_settings_stream_for_them() {
    let fake = Fake::start(|tag, _, id| match tag {
        "server.getConfig" => vec![ok(
            id,
            json!({"providers": [], "settings": {"usageLimitSources": {
                "off": {"kind": "cliproxy", "url": "https://hub", "enabled": false}}}}),
        )],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let limits = read_limits(&fake.client().await, false, NOW).await.unwrap();
    assert!(limits.is_empty());
    assert!(fake.payloads("subscribeServerConfig").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn usage_limit_sources_added_at_once_or_again_keep_one_entry_each() {
    let sources = Mutex::new(json!({}));
    let fake = Fake::start(move |tag, payload, id| {
        let mut sources = sources.lock().unwrap();
        for (source, entry) in payload["patch"]["usageLimitSources"]
            .as_object()
            .into_iter()
            .flatten()
        {
            sources[source] = entry.clone();
        }
        vec![ok(
            id,
            match tag {
                "server.getConfig" => json!({"settings": {"usageLimitSources": *sources}}),
                _ => json!({}),
            },
        )]
    })
    .await;
    let (client, edits) = (fake.client().await, tokio::sync::Mutex::default());
    let (one, two) = (hub("https://hub/one", "key"), hub("https://hub/two", "key"));
    let (first, second) = tokio::join!(add(&client, &edits, &one), add(&client, &edits, &two));
    first.and(second).unwrap();
    let assert_both = async || {
        let known = saved(&client).await.unwrap();
        let known: Vec<_> = known
            .iter()
            .map(|source| (source.id.as_str(), source.url.as_str()))
            .collect();
        assert_eq!(
            known,
            [
                ("cliproxy-hub", "https://hub/one"),
                ("cliproxy-hub-2", "https://hub/two")
            ]
        );
    };
    assert_both().await;
    for source in [&one, &two] {
        add(&client, &edits, source).await.unwrap();
    }
    assert_both().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_usage_limit_source_is_saved_once_per_address_and_its_key_is_never_shown() {
    let fake = Fake::start(|tag, payload, id| match tag {
        "server.getConfig" => vec![ok(
            id,
            json!({"settings": {"usageLimitSources": {
                "cliproxy-hub.example-8318": {"kind": "cliproxy", "label": "Old",
                    "url": "https://hub.example:8318", "enabled": false}}}}),
        )],
        _ if payload.to_string().contains("refused") => {
            vec![fail(id, json!("invalid key refused-key"))]
        }
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let client = fake.client().await;
    let known = saved(&client).await.unwrap();
    assert_eq!(known[0].id, "cliproxy-hub.example-8318");
    assert_eq!(known[0].label.as_deref(), Some("Old"));
    assert!(!known[0].enabled);

    add(
        &client,
        &tokio::sync::Mutex::default(),
        &hub(" https://hub.example:8318 ", " key "),
    )
    .await
    .unwrap();
    add(
        &client,
        &tokio::sync::Mutex::default(),
        &hub("https://hub.example:8318/two", "key"),
    )
    .await
    .unwrap();
    let quota = NewLimitSource {
        kind: LimitSourceKind::Http,
        label: None,
        ..hub("http://localhost/quota?team=1", "")
    };
    add(&client, &tokio::sync::Mutex::default(), &quota)
        .await
        .unwrap();
    remove(&client, "cliproxy-hub.example-8318").await.unwrap();
    let entry =
        |id: &str, entry: serde_json::Value| json!({"patch": {"usageLimitSources": {id: entry}}});
    assert_eq!(
        fake.payloads("server.updateSettings"),
        [
            entry(
                "cliproxy-hub.example-8318",
                json!({"kind": "cliproxy", "label": "Team hub",
                "url": "https://hub.example:8318", "managementKey": "key", "enabled": true})
            ),
            entry(
                "cliproxy-hub.example-8318-2",
                json!({"kind": "cliproxy", "label": "Team hub",
                "url": "https://hub.example:8318/two", "managementKey": "key", "enabled": true})
            ),
            entry(
                "http-localhost",
                json!({"kind": "http",
                "url": "http://localhost/quota?team=1", "managementKey": "", "enabled": true})
            ),
            entry("cliproxy-hub.example-8318", json!(null)),
        ]
    );

    let refused = hub("https://hub", "refused-key");
    assert_eq!(
        add(&client, &tokio::sync::Mutex::default(), &refused)
            .await
            .unwrap_err(),
        "T3 refused the key."
    );
    assert!(!format!("{refused:?}").contains("refused-key"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_usage_limit_source_needs_a_plain_web_address_and_a_hub_its_key() {
    let fake = Fake::start(|_, _, id| vec![ok(id, json!({}))]).await;
    let client = fake.client().await;
    for (source, problem) in [
        (
            hub("hub.example", "key"),
            "The address must start with http:// or https://.",
        ),
        (
            hub("file:///etc", "key"),
            "The address must start with http:// or https://.",
        ),
        (
            hub("https://me:pw@hub", "key"),
            "The address must not contain a user name or password.",
        ),
        (hub("https://hub", " "), "A hub needs its management key."),
    ] {
        assert_eq!(
            add(&client, &tokio::sync::Mutex::default(), &source)
                .await
                .unwrap_err(),
            problem
        );
    }
    assert!(fake.payloads("server.updateSettings").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reset_credit_of_a_hub_account_is_spent_through_its_source() {
    let fake = Fake::start(|_, _, id| vec![ok(id, json!({"outcome": "reset"}))]).await;
    use_reset_credit(
        &fake.client().await,
        "codex-1.json",
        Some("c1"),
        Some("hub"),
    )
    .await
    .unwrap();
    assert_eq!(
        fake.payloads("provider.consumeResetCredit"),
        [json!({"sourceId": "hub", "accountId": "codex-1.json", "creditId": "c1"})]
    );
}
