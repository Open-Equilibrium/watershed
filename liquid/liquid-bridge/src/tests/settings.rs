use meta_harness_core::{
    BranchNamingMode, HostSettings, HostSettingsPatch, KeepWhen, ProjectFile, ProjectFileStatus,
    ProjectScriptConfig, ProjectSettings, ProjectSettingsPatch, Retention, SettleAfter, SnoozeDay,
    SnoozePreset, WorktreeSubmodules, WritingMode, WritingStyle,
};

use crate::api::host_settings::{
    BridgeBranchNamingMode, BridgeHostSettings, BridgeHostSettingsPatch, BridgeKeepWhen,
    BridgeRetention, BridgeSnoozeDay, BridgeSnoozeKind, BridgeSnoozePreset,
    BridgeWorktreeSubmodules, BridgeWritingMode,
};
use crate::api::project_settings::{
    BridgeProjectAction, BridgeProjectFileStatus, BridgeProjectSettings, BridgeProjectSettingsPatch,
};

fn script(id: &str) -> ProjectScriptConfig {
    ProjectScriptConfig {
        id: id.to_owned(),
        name: format!("Run {id}"),
        command: format!("make {id}"),
        icon: "play".to_owned(),
        run_on_worktree_create: true,
        wait_for_setup: false,
        run_on_settle: true,
        stop_on_settle: false,
        preview_url: Some("http://localhost:3000".to_owned()),
        auto_open_preview: true,
    }
}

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
fn host_settings_cross_the_bridge_with_their_presets_and_disabled_timers() {
    let settings = HostSettings {
        settle_on_merge: true,
        settle_after: SettleAfter::Days(3),
        keep_pull_requests: false,
        start_from_remote: true,
        writing: WritingStyle {
            mode: WritingMode::Custom,
            custom_instructions: "Short.".to_owned(),
            follow_templates: true,
        },
        snooze_presets: vec![
            SnoozePreset::After { minutes: 45 },
            SnoozePreset::At {
                day: SnoozeDay::Sunday,
                time: "07:30".to_owned(),
            },
        ],
        auto_resume_limited_threads: true,
        snooze_limited_threads: false,
        add_project_base_directory: "/work".to_owned(),
        ghq_clone_layout: true,
        thread_title_instructions: "Title.".to_owned(),
        worktrees_directory: "/worktrees".to_owned(),
        worktree_submodules: WorktreeSubmodules::Recursive,
        branch_naming_mode: BranchNamingMode::Semantic,
        branch_name_prefix: "t3/".to_owned(),
        branch_name_instructions: "Name.".to_owned(),
        worktree_keep_when: KeepWhen::TrackedChanges,
        worktree_after: Retention::Days(7),
        worktree_settled_after: Retention::Off,
        worktree_on_delete: true,
        worktree_on_merge: false,
        worktree_unchanged: true,
    };

    let bridged = BridgeHostSettings::from(settings);

    assert_eq!(bridged.settle_after_days, Some(3));
    assert_eq!(bridged.writing_mode, BridgeWritingMode::Custom);
    assert_eq!(
        bridged.snooze_presets,
        vec![
            BridgeSnoozePreset {
                kind: BridgeSnoozeKind::After,
                minutes: 45,
                day: BridgeSnoozeDay::Today,
                time: String::new(),
            },
            BridgeSnoozePreset {
                kind: BridgeSnoozeKind::At,
                minutes: 0,
                day: BridgeSnoozeDay::Sunday,
                time: "07:30".to_owned(),
            },
        ]
    );
    assert_eq!(
        bridged.worktree_after,
        BridgeRetention {
            enabled: true,
            days: 7
        }
    );
    assert_eq!(
        bridged.worktree_settled_after,
        BridgeRetention {
            enabled: false,
            days: 0
        }
    );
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

#[test]
fn project_scripts_and_their_file_status_cross_the_bridge() {
    let settings = ProjectSettings {
        scripts: vec![script("build")],
        auto_pull: true,
        file: ProjectFile {
            status: ProjectFileStatus::Invalid,
            scripts: vec![script("test")],
        },
    };

    let bridged = BridgeProjectSettings::from(settings);

    assert!(bridged.auto_pull);
    assert_eq!(bridged.actions.len(), 1);
    assert_eq!(bridged.actions[0].id, "build");
    assert_eq!(
        bridged.actions[0].preview_url.as_deref(),
        Some("http://localhost:3000")
    );
    assert_eq!(bridged.file.status, BridgeProjectFileStatus::Invalid);
    assert_eq!(bridged.file.actions[0].command, "make test");

    for (status, expected) in [
        (ProjectFileStatus::Missing, BridgeProjectFileStatus::Missing),
        (ProjectFileStatus::Valid, BridgeProjectFileStatus::Valid),
    ] {
        let settings = ProjectSettings {
            scripts: Vec::new(),
            auto_pull: false,
            file: ProjectFile {
                status,
                scripts: Vec::new(),
            },
        };
        assert_eq!(BridgeProjectSettings::from(settings).file.status, expected);
    }

    let action = BridgeProjectAction::from(script("lint"));
    assert_eq!(ProjectScriptConfig::from(action), script("lint"));

    let patch = ProjectSettingsPatch::from(BridgeProjectSettingsPatch {
        actions: Some(vec![BridgeProjectAction::from(script("serve"))]),
        auto_pull: Some(false),
    });
    assert_eq!(patch.scripts, Some(vec![script("serve")]));
    assert_eq!(patch.auto_pull, Some(false));
    assert_eq!(
        ProjectSettingsPatch::from(BridgeProjectSettingsPatch::default()),
        ProjectSettingsPatch::default()
    );
}
