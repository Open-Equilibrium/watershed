use serde_json::json;

use crate::host_settings::{HostSettings, HostSettingsPatch, KeepWhen, Retention, SettleAfter};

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
}

#[test]
fn a_settings_patch_writes_only_the_fields_it_names_into_t3s_shape() {
    let patch = HostSettingsPatch {
        settle_after: Some(SettleAfter::Days(4)),
        worktree_keep_when: Some(KeepWhen::UncommittedChanges),
        worktree_after: Some(Retention::Off),
        worktree_on_delete: Some(true),
        auto_update_providers: Some(true),
        ..Default::default()
    };
    assert_eq!(
        patch.to_t3(),
        json!({"sidebarAutoSettleAfterDays": 4, "autoUpdateProviders": true, "storageCleanup": {
            "worktreeKeepWhen": "uncommitted-changes", "worktreeAfterDays": null,
            "worktreeOnDelete": true}})
    );
}
