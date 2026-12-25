use flutter_rust_bridge::frb;
use meta_harness_core::default_snooze_presets;

use crate::mirror::Mirror;

#[frb]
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
    #[frb(default = false)]
    pub auto_update_providers: bool,
    pub merge_method: BridgeDefaultMergeMethod,
    pub remove_agent_credits: bool,
    pub git_fetch_seconds: u32,
    pub continue_after_restarts: bool,
    pub keep_awake: bool,
    #[frb(default = false)]
    pub suggest_prompts: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeDefaultMergeMethod {
    LastSelected,
    Merge,
    Squash,
    Rebase,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeWritingMode {
    RepoConventions,
    ConventionalCommits,
    Custom,
}

#[frb]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeHostSettingsPatch {
    pub settle_on_merge: Option<bool>,
    pub settle_after_days: Option<u32>,
    #[frb(default = false)]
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
    pub auto_update_providers: Option<bool>,
    pub merge_method: Option<BridgeDefaultMergeMethod>,
    pub remove_agent_credits: Option<bool>,
    pub git_fetch_seconds: Option<u32>,
    pub continue_after_restarts: Option<bool>,
    pub keep_awake: Option<bool>,
    pub suggest_prompts: Option<bool>,
}

macro_rules! patched {
    ($settings:ident, $patch:ident: $($field:ident),*) => {{
        let BridgeHostSettingsPatch { settle_after_days, settle_after_off, $($field),* } = $patch;
        BridgeHostSettings {
            settle_after_days: settle_after_days
                .or($settings.settle_after_days)
                .filter(|_| !settle_after_off),
            worktree_policy_overrides: $settings.worktree_policy_overrides,
            $($field: $field.unwrap_or($settings.$field)),*
        }
    }};
}

#[frb(sync)]
pub fn patched_host_settings(
    settings: BridgeHostSettings,
    patch: BridgeHostSettingsPatch,
) -> BridgeHostSettings {
    patched!(settings, patch:
        settle_on_merge, keep_pull_requests, start_from_remote, writing_mode, custom_instructions,
        follow_templates, snooze_presets, auto_resume_limited_threads, snooze_limited_threads,
        add_project_base_directory, ghq_clone_layout, thread_title_instructions,
        worktrees_directory, worktree_submodules, branch_naming_mode, branch_name_prefix,
        branch_name_instructions, worktree_keep_when, worktree_after, worktree_settled_after,
        worktree_on_delete, worktree_on_merge, worktree_unchanged, workflows,
        auto_update_providers, merge_method, remove_agent_credits, git_fetch_seconds,
        continue_after_restarts, keep_awake, suggest_prompts
    )
}

#[frb(sync)]
pub fn snooze_defaults() -> Vec<BridgeSnoozePreset> {
    default_snooze_presets().mirror()
}
