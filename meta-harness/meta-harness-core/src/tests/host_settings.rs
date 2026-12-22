use serde_json::json;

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
}

#[test]
fn a_settings_patch_writes_only_the_fields_it_names_into_t3s_shape() {
    let patch = HostSettingsPatch {
        settle_after: Some(SettleAfter::Days(4)),
        worktree_keep_when: Some(KeepWhen::UncommittedChanges),
        worktree_after: Some(Retention::Off),
        worktree_on_delete: Some(true),
        ..Default::default()
    };
    assert_eq!(
        patch.to_t3(),
        json!({"sidebarAutoSettleAfterDays": 4, "storageCleanup": {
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

