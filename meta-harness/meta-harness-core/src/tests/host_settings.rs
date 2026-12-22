use serde_json::json;

use crate::ModelChoice;
use crate::host::model_fallback::{ModelFallback, fallback_for, switched_off_in};
use crate::host::project_settings::is_at;
use crate::host_settings::{
    DefaultMergeMethod, HostSettings, HostSettingsPatch, KeepWhen, Retention, SettleAfter,
};

#[test]
fn the_cleanup_policy_t3_applies_decides_which_retention_settings_show() {
    let storage = json!({"worktreeKeepWhen": "tracked-changes", "worktreeAfterDays": 5,
        "worktreeOnMerge": true, "worktreeOnDelete": true, "worktreeUnchanged": true});
    let custom = HostSettings::from_t3(&json!({"storageCleanup": storage,
        "worktreeCleanup": {"mode": "custom", "rules": {"worktreeKeepWhen": "any-local-files",
        "worktreeAfterDays": 2, "worktreeSettledAfterDays": 1}}}));
    assert_eq!(custom.worktree_keep_when, KeepWhen::AnyLocalFiles);
    assert_eq!(custom.worktree_after, Retention::Days(2));
    assert_eq!(custom.worktree_settled_after, Retention::Days(1));
    assert!(!custom.worktree_on_merge && custom.worktree_policy_overrides);

    let off = HostSettings::from_t3(&json!({"storageCleanup": storage,
        "worktreeCleanup": {"mode": "off"}}));
    assert_eq!(off.worktree_keep_when, KeepWhen::TrackedChanges);
    assert_eq!(off.worktree_after, Retention::Off);
    assert!(!off.worktree_on_delete && off.worktree_policy_overrides);

    let stored = HostSettings::from_t3(&json!({"storageCleanup": storage,
        "worktreeCleanup": {"mode": "default"}}));
    assert_eq!(stored.worktree_after, Retention::Days(5));
    assert!(stored.worktree_on_merge && !stored.worktree_policy_overrides);
    assert!(stored.settle_on_merge && stored.start_from_remote);
    assert_eq!(stored.branch_name_prefix, "t3");
    assert!(!stored.auto_update_providers);
    let on = HostSettings::from_t3(&json!({"autoUpdateProviders": true}));
    assert!(on.auto_update_providers);
    assert!(!stored.suggest_prompts);
    assert!(HostSettings::from_t3(&json!({"promptSuggestionsEnabled": true})).suggest_prompts);
}

#[test]
fn a_settings_patch_writes_only_the_fields_it_names_into_t3s_shape() {
    let patch = HostSettingsPatch {
        settle_after: Some(SettleAfter::Days(4)),
        worktree_keep_when: Some(KeepWhen::UncommittedChanges),
        worktree_after: Some(Retention::Off),
        worktree_on_delete: Some(true),
        auto_update_providers: Some(true),
        suggest_prompts: Some(false),
        ..Default::default()
    };
    assert_eq!(
        patch.to_t3(),
        json!({"sidebarAutoSettleAfterDays": 4, "autoUpdateProviders": true,
            "promptSuggestionsEnabled": false, "storageCleanup": {
            "worktreeKeepWhen": "uncommitted-changes", "worktreeAfterDays": null,
            "worktreeOnDelete": true}})
    );
}

#[test]
fn the_git_fetch_interval_is_the_one_t3s_background_activity_gives() {
    for (settings, seconds) in [
        (json!({}), 30),
        (json!({"automaticGitFetchInterval": 45_000}), 45),
        (
            json!({"backgroundActivity": {"profile": "performance", "overrides": {}}}),
            15,
        ),
        (
            json!({"backgroundActivity": {"profile": "battery-saver", "overrides": {}}}),
            0,
        ),
        (
            json!({"automaticGitFetchInterval": 30_000, "backgroundActivity": {
                "profile": "custom", "baseProfile": "performance",
                "overrides": {"automaticGitFetchInterval": 600_000}}}),
            600,
        ),
        (
            json!({"automaticGitFetchInterval": 45_000, "backgroundActivity": {
                "profile": "custom", "overrides": {"pauseWhenOnBattery": true}}}),
            30,
        ),
    ] {
        assert_eq!(
            HostSettings::from_t3(&settings).git_fetch_seconds,
            seconds,
            "{settings}"
        );
    }
}

#[test]
fn git_and_restart_settings_start_and_are_written_as_t3_has_them() {
    let fresh = HostSettings::from_t3(&json!({}));
    assert_eq!(fresh.merge_method, DefaultMergeMethod::LastSelected);
    assert!(fresh.continue_after_restarts && fresh.keep_awake && !fresh.remove_agent_credits);
    let patch = HostSettingsPatch {
        merge_method: Some(DefaultMergeMethod::LastSelected),
        remove_agent_credits: Some(true),
        git_fetch_seconds: Some(60),
        continue_after_restarts: Some(false),
        keep_awake: Some(false),
        ..Default::default()
    };
    let written = json!({"pullRequestMergeMethod": null, "removeAgentCreditsOnMerge": true,
        "automaticGitFetchInterval": 60_000, "continueThreadsAfterServerUpdate": false,
        "keepAwakeWhileAgentsWork": false});
    assert_eq!(patch.to_t3(), written);
}

fn chosen(instance: &str, model: &str) -> ModelChoice {
    ModelChoice {
        instance: instance.to_owned(),
        model: model.to_owned(),
        options: Vec::new(),
    }
}

fn used(id: &str, percent: u32) -> serde_json::Value {
    json!({"id": id, "usedPercent": percent, "resetsAt": "1970-01-01T00:00:10.000Z"})
}

fn provider(driver: &str, windows: Vec<serde_json::Value>) -> serde_json::Value {
    json!({"instanceId": driver, "driver": driver, "displayName": format!("{driver} name"),
        "enabled": true, "installed": true, "auth": {"status": "authenticated"},
        "usageLimits": {"windows": windows}})
}

fn falls_back(limited: serde_json::Value, model: &str, now_ms: i64) -> bool {
    let instance = limited["instanceId"].as_str().unwrap().to_owned();
    let config = json!({"providers": [limited, provider("spare", vec![])],
        "settings": {"fallbackModelSelection": {"instanceId": "spare", "model": "spare-1"}}});
    fallback_for(&config, &chosen(&instance, model), now_ms).is_some()
}

#[test]
fn a_model_falls_back_only_while_its_own_allowance_is_used_up() {
    let opus = "claude-opus-5-5";
    let claude = |windows| provider("claudeAgent", windows);
    assert!(falls_back(claude(vec![used("five_hour", 100)]), opus, 0));
    assert!(!falls_back(claude(vec![used("five_hour", 99)]), opus, 0));
    assert!(!falls_back(
        claude(vec![used("five_hour", 100)]),
        opus,
        10_000
    ));
    assert!(falls_back(
        claude(vec![used("seven_day_opus", 100)]),
        opus,
        0
    ));
    assert!(!falls_back(
        claude(vec![used("seven_day_sonnet", 100)]),
        opus,
        0
    ));
    let spent = vec![used("five_hour", 1), used("monthly_spend", 100)];
    assert!(!falls_back(claude(spent), opus, 0));
    assert!(falls_back(
        claude(vec![used("monthly_spend", 100)]),
        opus,
        0
    ));

    let credits = vec![used("primary", 5), used("individual", 100)];
    assert!(!falls_back(provider("codex", credits), "gpt-6-1", 0));
    assert!(falls_back(
        provider("codex", vec![used("individual", 100)]),
        "gpt-6-1",
        0
    ));

    let api = vec![used("apiPercentUsed", 100), used("autoPercentUsed", 5)];
    assert!(falls_back(
        provider("cursor", api.clone()),
        "claude-opus-5-5",
        0
    ));
    assert!(!falls_back(provider("cursor", api), "composer-2", 0));

    let pools = vec![used("3p-weekly", 100), used("gemini-weekly", 5)];
    assert!(falls_back(
        provider("antigravity", pools.clone()),
        "claude-opus-5-5",
        0
    ));
    assert!(!falls_back(
        provider("antigravity", pools),
        "gemini-4-pro",
        0
    ));

    let mut named = provider("antigravity", vec![used("gemini-weekly", 100)]);
    named["models"] = json!([{"slug": "gemini-4-pro", "aliases": ["default"]}]);
    for listed in ["gemini-4-pro", "default"] {
        named["usageLimits"]["windows"][0]["modelIds"] = json!([listed]);
        assert!(falls_back(named.clone(), "default", 0), "{listed}");
    }
    named["usageLimits"]["windows"][0]["modelIds"] = json!(["gemini-4-flash"]);
    assert!(!falls_back(named, "default", 0));

    let go = provider("opencode", vec![used("go_weekly", 100)]);
    assert!(falls_back(go.clone(), "opencode-go/glm", 0));
    assert!(!falls_back(go, "anthropic/claude", 0));

    let mut scoped = used("weekly", 100);
    scoped["modelIds"] = json!(["other"]);
    assert!(!falls_back(provider("other", vec![scoped]), "mine", 0));
}

#[test]
fn a_fallback_that_cannot_run_is_not_offered() {
    let wanted = chosen("claudeAgent", "claude-opus-5-5");
    let with = |changes: serde_json::Value| {
        let mut spare = provider("spare", vec![]);
        for (key, value) in changes.as_object().unwrap() {
            spare[key] = value.clone();
        }
        json!({"providers": [provider("claudeAgent", vec![used("five_hour", 100)]), spare],
            "settings": {"fallbackModelSelection": {"instanceId": "spare", "model": "spare-1"}}})
    };
    assert_eq!(
        fallback_for(&with(json!({})), &wanted, 0),
        Some(ModelFallback {
            choice: chosen("spare", "spare-1"),
            provider: "claudeAgent name".to_owned(),
            resets_ms: Some(10_000),
        })
    );
    for changes in [
        json!({"enabled": false}),
        json!({"installed": false}),
        json!({"auth": {"status": "unauthenticated"}}),
        json!({"availability": "unavailable"}),
        json!({"status": "error"}),
        json!({"status": "disabled"}),
        json!({"usageLimits": {"windows": [used("weekly", 100)]}}),
    ] {
        assert_eq!(
            fallback_for(&with(changes.clone()), &wanted, 0),
            None,
            "{changes}"
        );
    }
    assert!(fallback_for(&with(json!({"status": "warning"})), &wanted, 0).is_some());
    let mut unset = with(json!({}));
    unset["settings"]["fallbackModelSelection"] = serde_json::Value::Null;
    assert_eq!(fallback_for(&unset, &wanted, 0), None);
}

#[test]
fn only_the_project_that_switched_a_provider_off_loses_it() {
    let settings = json!({"projectSettingsOverrides": {
        "off": {"providerInstances": {"spare": {"enabled": false}}},
        "on": {"providerInstances": {"spare": {"enabled": true}}},
        "other": {"providerInstances": {"codex": {"enabled": false}}},
    }});
    let off =
        ["off", "on", "other", "none"].map(|project| switched_off_in(&settings, project, "spare"));
    assert_eq!(off, [true, false, false, false]);
}

#[test]
fn a_project_is_found_by_every_spelling_of_its_folder() {
    let project = json!({"workspaceRoot": "/work/demo"});
    let found = ["/work/demo", "/work/demo/", "/work/./demo", "/work/demo2"]
        .map(|root| is_at(&project, root));
    assert_eq!(found, [true, true, true, false]);
    assert!(!is_at(&json!({}), ""));
}
