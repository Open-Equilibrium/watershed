use meta_harness_core::{
    BranchNamingMode, HostSettingsPatch, KeepWhen, Retention, SettleAfter, SnoozeDay, SnoozePreset,
    WorktreeSubmodules, WritingMode,
};

use crate::api::host_settings::{
    BridgeBranchNamingMode, BridgeHostSettingsPatch, BridgeKeepWhen, BridgeRetention,
    BridgeSnoozeDay, BridgeSnoozeKind, BridgeSnoozePreset, BridgeWorktreeSubmodules,
    BridgeWritingMode,
};

#[test]
fn every_host_setting_choice_survives_the_bridge_in_both_directions() {
    for day in [
        SnoozeDay::Today,
        SnoozeDay::Tomorrow,
        SnoozeDay::Monday,
        SnoozeDay::Tuesday,
        SnoozeDay::Wednesday,
        SnoozeDay::Thursday,
        SnoozeDay::Friday,
        SnoozeDay::Saturday,
        SnoozeDay::Sunday,
    ] {
        assert_eq!(SnoozeDay::from(BridgeSnoozeDay::from(day)), day);
    }
    for mode in [
        WritingMode::RepoConventions,
        WritingMode::ConventionalCommits,
        WritingMode::Custom,
    ] {
        assert_eq!(WritingMode::from(BridgeWritingMode::from(mode)), mode);
    }
    for submodules in [
        WorktreeSubmodules::Inherit,
        WorktreeSubmodules::Recursive,
        WorktreeSubmodules::TopLevel,
        WorktreeSubmodules::Skip,
    ] {
        assert_eq!(
            WorktreeSubmodules::from(BridgeWorktreeSubmodules::from(submodules)),
            submodules
        );
    }
    for mode in [
        BranchNamingMode::Static,
        BranchNamingMode::Semantic,
        BranchNamingMode::Custom,
    ] {
        assert_eq!(
            BranchNamingMode::from(BridgeBranchNamingMode::from(mode)),
            mode
        );
    }
    for keep in [
        KeepWhen::AnyLocalFiles,
        KeepWhen::UncommittedChanges,
        KeepWhen::TrackedChanges,
    ] {
        assert_eq!(KeepWhen::from(BridgeKeepWhen::from(keep)), keep);
    }
    for retention in [Retention::Off, Retention::Days(7)] {
        assert_eq!(Retention::from(BridgeRetention::from(retention)), retention);
    }
}

#[test]
fn a_host_settings_patch_applies_only_the_fields_it_names() {
    let patch = BridgeHostSettingsPatch {
        settle_after_off: true,
        writing_mode: Some(BridgeWritingMode::ConventionalCommits),
        follow_templates: Some(false),
        snooze_presets: Some(vec![BridgeSnoozePreset {
            kind: BridgeSnoozeKind::After,
            minutes: 10,
            day: BridgeSnoozeDay::Today,
            time: String::new(),
        }]),
        worktree_submodules: Some(BridgeWorktreeSubmodules::Skip),
        branch_naming_mode: Some(BridgeBranchNamingMode::Custom),
        worktree_keep_when: Some(BridgeKeepWhen::AnyLocalFiles),
        worktree_after: Some(BridgeRetention {
            enabled: true,
            days: 4,
        }),
        worktree_settled_after: Some(BridgeRetention {
            enabled: false,
            days: 0,
        }),
        ..Default::default()
    };

    let core = HostSettingsPatch::from(patch);

    assert_eq!(core.settle_after, Some(SettleAfter::Off));
    assert_eq!(core.writing.mode, Some(WritingMode::ConventionalCommits));
    assert_eq!(core.writing.follow_templates, Some(false));
    assert_eq!(
        core.snooze_presets,
        Some(vec![SnoozePreset::After { minutes: 10 }])
    );
    assert_eq!(core.worktree_submodules, Some(WorktreeSubmodules::Skip));
    assert_eq!(core.branch_naming_mode, Some(BranchNamingMode::Custom));
    assert_eq!(core.worktree_keep_when, Some(KeepWhen::AnyLocalFiles));
    assert_eq!(core.worktree_after, Some(Retention::Days(4)));
    assert_eq!(core.worktree_settled_after, Some(Retention::Off));
    assert_eq!(core.settle_on_merge, None);
    assert_eq!(core.writing.custom_instructions, None);

    let timed = HostSettingsPatch::from(BridgeHostSettingsPatch {
        settle_after_days: Some(2),
        ..Default::default()
    });
    assert_eq!(timed.settle_after, Some(SettleAfter::Days(2)));
}
