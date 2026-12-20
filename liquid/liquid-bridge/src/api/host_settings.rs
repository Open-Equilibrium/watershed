use meta_harness_core::{
    BranchNamingMode, HostSettings, HostSettingsPatch, KeepWhen, Retention, SettleAfter, SnoozeDay,
    SnoozePreset, WorktreeSubmodules, WritingMode, WritingStylePatch,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHostSettings {
    pub settle_on_merge: bool,
    pub settle_after_days: Option<u32>,
    pub keep_pull_requests: bool,
    pub start_from_remote: bool,
    pub writing_mode: BridgeWritingMode,
    pub custom_instructions: String,
    pub follow_templates: bool,
    pub snooze_presets: Vec<BridgeSnoozePreset>,
    pub auto_resume_limited_threads: bool,
    pub snooze_limited_threads: bool,
    pub add_project_base_directory: String,
    pub ghq_clone_layout: bool,
    pub thread_title_instructions: String,
    pub worktrees_directory: String,
    pub worktree_submodules: BridgeWorktreeSubmodules,
    pub branch_naming_mode: BridgeBranchNamingMode,
    pub branch_name_prefix: String,
    pub branch_name_instructions: String,
    pub worktree_keep_when: BridgeKeepWhen,
    pub worktree_after: BridgeRetention,
    pub worktree_settled_after: BridgeRetention,
    pub worktree_on_delete: bool,
    pub worktree_on_merge: bool,
    pub worktree_unchanged: bool,
    pub worktree_policy_overrides: bool,
    pub workflows: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeWorktreeSubmodules {
    Inherit,
    Recursive,
    TopLevel,
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeBranchNamingMode {
    Static,
    Semantic,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeKeepWhen {
    AnyLocalFiles,
    UncommittedChanges,
    TrackedChanges,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeRetention {
    pub enabled: bool,
    pub days: u32,
}

impl From<WorktreeSubmodules> for BridgeWorktreeSubmodules {
    fn from(submodules: WorktreeSubmodules) -> Self {
        match submodules {
            WorktreeSubmodules::Inherit => Self::Inherit,
            WorktreeSubmodules::Recursive => Self::Recursive,
            WorktreeSubmodules::TopLevel => Self::TopLevel,
            WorktreeSubmodules::Skip => Self::Skip,
        }
    }
}

impl From<BridgeWorktreeSubmodules> for WorktreeSubmodules {
    fn from(submodules: BridgeWorktreeSubmodules) -> Self {
        match submodules {
            BridgeWorktreeSubmodules::Inherit => Self::Inherit,
            BridgeWorktreeSubmodules::Recursive => Self::Recursive,
            BridgeWorktreeSubmodules::TopLevel => Self::TopLevel,
            BridgeWorktreeSubmodules::Skip => Self::Skip,
        }
    }
}

impl From<BranchNamingMode> for BridgeBranchNamingMode {
    fn from(mode: BranchNamingMode) -> Self {
        match mode {
            BranchNamingMode::Static => Self::Static,
            BranchNamingMode::Semantic => Self::Semantic,
            BranchNamingMode::Custom => Self::Custom,
        }
    }
}

impl From<BridgeBranchNamingMode> for BranchNamingMode {
    fn from(mode: BridgeBranchNamingMode) -> Self {
        match mode {
            BridgeBranchNamingMode::Static => Self::Static,
            BridgeBranchNamingMode::Semantic => Self::Semantic,
            BridgeBranchNamingMode::Custom => Self::Custom,
        }
    }
}

impl From<KeepWhen> for BridgeKeepWhen {
    fn from(keep: KeepWhen) -> Self {
        match keep {
            KeepWhen::AnyLocalFiles => Self::AnyLocalFiles,
            KeepWhen::UncommittedChanges => Self::UncommittedChanges,
            KeepWhen::TrackedChanges => Self::TrackedChanges,
        }
    }
}

impl From<BridgeKeepWhen> for KeepWhen {
    fn from(keep: BridgeKeepWhen) -> Self {
        match keep {
            BridgeKeepWhen::AnyLocalFiles => Self::AnyLocalFiles,
            BridgeKeepWhen::UncommittedChanges => Self::UncommittedChanges,
            BridgeKeepWhen::TrackedChanges => Self::TrackedChanges,
        }
    }
}

impl From<Retention> for BridgeRetention {
    fn from(retention: Retention) -> Self {
        match retention {
            Retention::Off => Self {
                enabled: false,
                days: 0,
            },
            Retention::Days(days) => Self {
                enabled: true,
                days,
            },
        }
    }
}

impl From<BridgeRetention> for Retention {
    fn from(retention: BridgeRetention) -> Self {
        if retention.enabled {
            Self::Days(retention.days)
        } else {
            Self::Off
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSnoozePreset {
    pub kind: BridgeSnoozeKind,
    pub minutes: u32,
    pub day: BridgeSnoozeDay,
    pub time: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSnoozeKind {
    After,
    At,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSnoozeDay {
    Today,
    Tomorrow,
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl From<SnoozeDay> for BridgeSnoozeDay {
    fn from(day: SnoozeDay) -> Self {
        match day {
            SnoozeDay::Today => Self::Today,
            SnoozeDay::Tomorrow => Self::Tomorrow,
            SnoozeDay::Monday => Self::Monday,
            SnoozeDay::Tuesday => Self::Tuesday,
            SnoozeDay::Wednesday => Self::Wednesday,
            SnoozeDay::Thursday => Self::Thursday,
            SnoozeDay::Friday => Self::Friday,
            SnoozeDay::Saturday => Self::Saturday,
            SnoozeDay::Sunday => Self::Sunday,
        }
    }
}

impl From<BridgeSnoozeDay> for SnoozeDay {
    fn from(day: BridgeSnoozeDay) -> Self {
        match day {
            BridgeSnoozeDay::Today => Self::Today,
            BridgeSnoozeDay::Tomorrow => Self::Tomorrow,
            BridgeSnoozeDay::Monday => Self::Monday,
            BridgeSnoozeDay::Tuesday => Self::Tuesday,
            BridgeSnoozeDay::Wednesday => Self::Wednesday,
            BridgeSnoozeDay::Thursday => Self::Thursday,
            BridgeSnoozeDay::Friday => Self::Friday,
            BridgeSnoozeDay::Saturday => Self::Saturday,
            BridgeSnoozeDay::Sunday => Self::Sunday,
        }
    }
}

impl From<SnoozePreset> for BridgeSnoozePreset {
    fn from(preset: SnoozePreset) -> Self {
        match preset {
            SnoozePreset::After { minutes } => Self {
                kind: BridgeSnoozeKind::After,
                minutes,
                day: BridgeSnoozeDay::Today,
                time: String::new(),
            },
            SnoozePreset::At { day, time } => Self {
                kind: BridgeSnoozeKind::At,
                minutes: 0,
                day: day.into(),
                time,
            },
        }
    }
}

impl From<BridgeSnoozePreset> for SnoozePreset {
    fn from(preset: BridgeSnoozePreset) -> Self {
        match preset.kind {
            BridgeSnoozeKind::After => Self::After {
                minutes: preset.minutes,
            },
            BridgeSnoozeKind::At => Self::At {
                day: preset.day.into(),
                time: preset.time,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeWritingMode {
    RepoConventions,
    ConventionalCommits,
    Custom,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeHostSettingsPatch {
    pub settle_on_merge: Option<bool>,
    pub settle_after_days: Option<u32>,
    pub settle_after_off: bool,
    pub keep_pull_requests: Option<bool>,
    pub start_from_remote: Option<bool>,
    pub writing_mode: Option<BridgeWritingMode>,
    pub custom_instructions: Option<String>,
    pub follow_templates: Option<bool>,
    pub snooze_presets: Option<Vec<BridgeSnoozePreset>>,
    pub auto_resume_limited_threads: Option<bool>,
    pub snooze_limited_threads: Option<bool>,
    pub add_project_base_directory: Option<String>,
    pub ghq_clone_layout: Option<bool>,
    pub thread_title_instructions: Option<String>,
    pub worktrees_directory: Option<String>,
    pub worktree_submodules: Option<BridgeWorktreeSubmodules>,
    pub branch_naming_mode: Option<BridgeBranchNamingMode>,
    pub branch_name_prefix: Option<String>,
    pub branch_name_instructions: Option<String>,
    pub worktree_keep_when: Option<BridgeKeepWhen>,
    pub worktree_after: Option<BridgeRetention>,
    pub worktree_settled_after: Option<BridgeRetention>,
    pub worktree_on_delete: Option<bool>,
    pub worktree_on_merge: Option<bool>,
    pub worktree_unchanged: Option<bool>,
    pub workflows: Option<bool>,
}

impl From<WritingMode> for BridgeWritingMode {
    fn from(mode: WritingMode) -> Self {
        match mode {
            WritingMode::RepoConventions => Self::RepoConventions,
            WritingMode::ConventionalCommits => Self::ConventionalCommits,
            WritingMode::Custom => Self::Custom,
        }
    }
}

impl From<BridgeWritingMode> for WritingMode {
    fn from(mode: BridgeWritingMode) -> Self {
        match mode {
            BridgeWritingMode::RepoConventions => Self::RepoConventions,
            BridgeWritingMode::ConventionalCommits => Self::ConventionalCommits,
            BridgeWritingMode::Custom => Self::Custom,
        }
    }
}

impl From<HostSettings> for BridgeHostSettings {
    fn from(settings: HostSettings) -> Self {
        Self {
            settle_on_merge: settings.settle_on_merge,
            settle_after_days: match settings.settle_after {
                SettleAfter::Off => None,
                SettleAfter::Days(days) => Some(days),
            },
            keep_pull_requests: settings.keep_pull_requests,
            start_from_remote: settings.start_from_remote,
            writing_mode: settings.writing.mode.into(),
            custom_instructions: settings.writing.custom_instructions,
            follow_templates: settings.writing.follow_templates,
            snooze_presets: settings
                .snooze_presets
                .into_iter()
                .map(Into::into)
                .collect(),
            auto_resume_limited_threads: settings.auto_resume_limited_threads,
            snooze_limited_threads: settings.snooze_limited_threads,
            add_project_base_directory: settings.add_project_base_directory,
            ghq_clone_layout: settings.ghq_clone_layout,
            thread_title_instructions: settings.thread_title_instructions,
            worktrees_directory: settings.worktrees_directory,
            worktree_submodules: settings.worktree_submodules.into(),
            branch_naming_mode: settings.branch_naming_mode.into(),
            branch_name_prefix: settings.branch_name_prefix,
            branch_name_instructions: settings.branch_name_instructions,
            worktree_keep_when: settings.worktree_keep_when.into(),
            worktree_after: settings.worktree_after.into(),
            worktree_settled_after: settings.worktree_settled_after.into(),
            worktree_on_delete: settings.worktree_on_delete,
            worktree_on_merge: settings.worktree_on_merge,
            worktree_unchanged: settings.worktree_unchanged,
            worktree_policy_overrides: settings.worktree_policy_overrides,
            workflows: settings.workflows,
        }
    }
}

impl From<BridgeHostSettingsPatch> for HostSettingsPatch {
    fn from(patch: BridgeHostSettingsPatch) -> Self {
        let settle_after = if patch.settle_after_off {
            Some(SettleAfter::Off)
        } else {
            patch.settle_after_days.map(SettleAfter::Days)
        };
        Self {
            settle_on_merge: patch.settle_on_merge,
            settle_after,
            keep_pull_requests: patch.keep_pull_requests,
            start_from_remote: patch.start_from_remote,
            writing: WritingStylePatch {
                mode: patch.writing_mode.map(WritingMode::from),
                custom_instructions: patch.custom_instructions,
                follow_templates: patch.follow_templates,
            },
            snooze_presets: patch
                .snooze_presets
                .map(|presets| presets.into_iter().map(Into::into).collect()),
            auto_resume_limited_threads: patch.auto_resume_limited_threads,
            snooze_limited_threads: patch.snooze_limited_threads,
            add_project_base_directory: patch.add_project_base_directory,
            ghq_clone_layout: patch.ghq_clone_layout,
            thread_title_instructions: patch.thread_title_instructions,
            worktrees_directory: patch.worktrees_directory,
            worktree_submodules: patch.worktree_submodules.map(Into::into),
            branch_naming_mode: patch.branch_naming_mode.map(Into::into),
            branch_name_prefix: patch.branch_name_prefix,
            branch_name_instructions: patch.branch_name_instructions,
            worktree_keep_when: patch.worktree_keep_when.map(Into::into),
            worktree_after: patch.worktree_after.map(Into::into),
            worktree_settled_after: patch.worktree_settled_after.map(Into::into),
            worktree_on_delete: patch.worktree_on_delete,
            worktree_on_merge: patch.worktree_on_merge,
            worktree_unchanged: patch.worktree_unchanged,
            workflows: patch.workflows,
        }
    }
}
