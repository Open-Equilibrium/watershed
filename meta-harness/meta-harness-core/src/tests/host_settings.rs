use serde_json::json;

use crate::host_settings::{HostSettings, HostSettingsPatch, KeepWhen, Retention, SettleAfter};

#[test]
fn the_cleanup_policy_t3_applies_decides_which_retention_settings_show() {
    let storage = json!({
        "worktreeKeepWhen": "tracked-changes",
        "worktreeAfterDays": 5,
        "worktreeSettledAfterDays": null,
        "worktreeOnMerge": true,
        "worktreeOnDelete": true,
        "worktreeUnchanged": true,
    });
    let custom = HostSettings::from_t3(&json!({
        "storageCleanup": storage,
        "worktreeCleanup": {"mode": "custom", "rules": {
            "worktreeKeepWhen": "any-local-files",
            "worktreeAfterDays": 2,
            "worktreeSettledAfterDays": 1,
            "worktreeOnMerge": false,
            "worktreeOnDelete": false,
            "worktreeUnchanged": false,
        }},
    }));
    assert_eq!(custom.worktree_keep_when, KeepWhen::AnyLocalFiles);
    assert_eq!(custom.worktree_after, Retention::Days(2));
    assert_eq!(custom.worktree_settled_after, Retention::Days(1));
    assert!(!custom.worktree_on_merge);

    let off = HostSettings::from_t3(&json!({
        "storageCleanup": storage,
        "worktreeCleanup": {"mode": "off"},
    }));
    assert_eq!(off.worktree_keep_when, KeepWhen::TrackedChanges);
    assert_eq!(off.worktree_after, Retention::Off);
    assert_eq!(off.worktree_settled_after, Retention::Off);
    assert!(!off.worktree_on_merge && !off.worktree_on_delete && !off.worktree_unchanged);

    let stored = HostSettings::from_t3(&json!({"storageCleanup": storage}));
    assert_eq!(stored.worktree_after, Retention::Days(5));
    assert_eq!(stored.worktree_settled_after, Retention::Off);
    assert!(stored.worktree_on_merge);
}

#[test]
fn a_worktree_cleanup_policy_in_custom_or_off_mode_overrides_the_storage_rules() {
    let storage = json!({"worktreeOnDelete": true});
    let custom = HostSettings::from_t3(&json!({
        "storageCleanup": storage,
        "worktreeCleanup": {"mode": "custom", "rules": {"worktreeOnDelete": false}},
    }));
    assert!(custom.worktree_policy_overrides);
    let off = HostSettings::from_t3(&json!({
        "storageCleanup": storage,
        "worktreeCleanup": {"mode": "off"},
    }));
    assert!(off.worktree_policy_overrides);
    let default = HostSettings::from_t3(&json!({
        "storageCleanup": storage,
        "worktreeCleanup": {"mode": "default"},
    }));
    assert!(!default.worktree_policy_overrides);
    assert!(!HostSettings::from_t3(&json!({"storageCleanup": storage})).worktree_policy_overrides);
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
    let written = patch.to_t3();
    assert_eq!(written["sidebarAutoSettleAfterDays"], json!(4));
    assert_eq!(
        written["storageCleanup"],
        json!({
            "worktreeKeepWhen": "uncommitted-changes",
            "worktreeAfterDays": null,
            "worktreeOnDelete": true,
        })
    );
    assert!(written.get("snoozePresets").is_none());
}
