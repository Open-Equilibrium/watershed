//! The T3 server settings that Liquid shows under Threads, Worktrees, Projects, Source control and
//! Providers. Each is T3's own setting, read and written through T3's settings RPC; no other key is
//! read or written.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// T3's `sidebarAutoSettleAfterDays`: settle after this many days without activity, or never.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettleAfter {
    Off,
    Days(u32),
}

/// T3's `sourceControlWritingStyle.mode`: how commit and pull request text is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WritingMode {
    RepoConventions,
    ConventionalCommits,
    Custom,
}

/// T3's `sourceControlWritingStyle`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WritingStyle {
    pub mode: WritingMode,
    pub custom_instructions: String,
    pub follow_templates: bool,
}

/// The writing style fields to change; a field left `None` keeps T3's value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WritingStylePatch {
    pub mode: Option<WritingMode>,
    pub custom_instructions: Option<String>,
    pub follow_templates: Option<bool>,
}

/// T3's `worktreeSubmodules`: how new worktrees populate git submodules. `Inherit` is T3's null,
/// which takes the project's t3.json, then recursive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeSubmodules {
    Inherit,
    Recursive,
    TopLevel,
    Skip,
}

/// T3's `branchNamingMode`: how new worktree branches are named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchNamingMode {
    Static,
    Semantic,
    Custom,
}

/// T3's `worktreeKeepWhen`: which local files keep a worktree from cleanup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeepWhen {
    AnyLocalFiles,
    UncommittedChanges,
    TrackedChanges,
}

/// A cleanup age in T3's `storageCleanup`: off, or after this many days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Retention {
    Off,
    Days(u32),
}

/// T3's `snoozePresets` entry: a snooze option that wakes after a duration, or at a time of day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SnoozePreset {
    After { minutes: u32 },
    At { day: SnoozeDay, time: String },
}

/// The day of an `at` snooze option; a weekday is its next occurrence after today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnoozeDay {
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

/// T3's default snooze options, which T3 uses until the person changes them.
pub fn default_snooze_presets() -> Vec<SnoozePreset> {
    vec![
        SnoozePreset::After { minutes: 60 },
        SnoozePreset::After { minutes: 180 },
        SnoozePreset::At {
            day: SnoozeDay::Today,
            time: "18:00".to_owned(),
        },
        SnoozePreset::At {
            day: SnoozeDay::Tomorrow,
            time: "09:00".to_owned(),
        },
        SnoozePreset::At {
            day: SnoozeDay::Monday,
            time: "09:00".to_owned(),
        },
    ]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostSettings {
    pub settle_on_merge: bool,
    pub settle_after: SettleAfter,
    pub keep_pull_requests: bool,
    pub start_from_remote: bool,
    pub writing: WritingStyle,
    pub snooze_presets: Vec<SnoozePreset>,
    pub auto_resume_limited_threads: bool,
    pub snooze_limited_threads: bool,
    pub add_project_base_directory: String,
    pub ghq_clone_layout: bool,
    pub thread_title_instructions: String,
    pub worktrees_directory: String,
    pub worktree_submodules: WorktreeSubmodules,
    pub branch_naming_mode: BranchNamingMode,
    pub branch_name_prefix: String,
    pub branch_name_instructions: String,
    pub worktree_keep_when: KeepWhen,
    pub worktree_after: Retention,
    pub worktree_settled_after: Retention,
    pub worktree_on_delete: bool,
    pub worktree_on_merge: bool,
    pub worktree_unchanged: bool,
}

/// The settings to change; a field left `None` keeps T3's value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostSettingsPatch {
    pub settle_on_merge: Option<bool>,
    pub settle_after: Option<SettleAfter>,
    pub keep_pull_requests: Option<bool>,
    pub start_from_remote: Option<bool>,
    pub writing: WritingStylePatch,
    pub snooze_presets: Option<Vec<SnoozePreset>>,
    pub auto_resume_limited_threads: Option<bool>,
    pub snooze_limited_threads: Option<bool>,
    pub add_project_base_directory: Option<String>,
    pub ghq_clone_layout: Option<bool>,
    pub thread_title_instructions: Option<String>,
    pub worktrees_directory: Option<String>,
    pub worktree_submodules: Option<WorktreeSubmodules>,
    pub branch_naming_mode: Option<BranchNamingMode>,
    pub branch_name_prefix: Option<String>,
    pub branch_name_instructions: Option<String>,
    pub worktree_keep_when: Option<KeepWhen>,
    pub worktree_after: Option<Retention>,
    pub worktree_settled_after: Option<Retention>,
    pub worktree_on_delete: Option<bool>,
    pub worktree_on_merge: Option<bool>,
    pub worktree_unchanged: Option<bool>,
}

impl HostSettings {
    /// Reads T3's settings object; a key T3 does not send takes T3's default.
    pub fn from_t3(settings: &Value) -> Self {
        let cleanup = &effective_cleanup(settings);
        Self {
            settle_on_merge: settings["sidebarAutoSettleOnMerge"]
                .as_bool()
                .unwrap_or(true),
            settle_after: settings["sidebarAutoSettleAfterDays"]
                .as_u64()
                .and_then(|days| u32::try_from(days).ok())
                .map_or(SettleAfter::Off, SettleAfter::Days),
            keep_pull_requests: settings["sidebarAutoSettleKeepPullRequests"]
                .as_bool()
                .unwrap_or(false),
            start_from_remote: settings["newWorktreesStartFromOrigin"]
                .as_bool()
                .unwrap_or(true),
            writing: WritingStyle::from_t3(&settings["sourceControlWritingStyle"]),
            snooze_presets: settings["snoozePresets"].as_array().map_or_else(
                default_snooze_presets,
                |presets| {
                    presets
                        .iter()
                        .filter_map(|preset| serde_json::from_value(preset.clone()).ok())
                        .collect()
                },
            ),
            auto_resume_limited_threads: settings["autoResumeLimitedThreads"]
                .as_bool()
                .unwrap_or(false),
            snooze_limited_threads: settings["snoozeLimitedThreads"].as_bool().unwrap_or(false),
            add_project_base_directory: settings["addProjectBaseDirectory"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            ghq_clone_layout: settings["ghqCloneLayout"].as_bool().unwrap_or(false),
            thread_title_instructions: settings["threadTitleInstructions"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            worktrees_directory: settings["worktreesDirectory"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            worktree_submodules: match settings["worktreeSubmodules"].as_str() {
                Some("recursive") => WorktreeSubmodules::Recursive,
                Some("top-level") => WorktreeSubmodules::TopLevel,
                Some("none") => WorktreeSubmodules::Skip,
                _ => WorktreeSubmodules::Inherit,
            },
            branch_naming_mode: serde_json::from_value(settings["branchNamingMode"].clone())
                .unwrap_or(BranchNamingMode::Static),
            branch_name_prefix: settings["branchNamePrefix"]
                .as_str()
                .unwrap_or("t3")
                .to_owned(),
            branch_name_instructions: settings["branchNameInstructions"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            worktree_keep_when: serde_json::from_value(cleanup["worktreeKeepWhen"].clone())
                .unwrap_or(KeepWhen::UncommittedChanges),
            worktree_after: retention(&cleanup["worktreeAfterDays"]),
            worktree_settled_after: retention(&cleanup["worktreeSettledAfterDays"]),
            worktree_on_delete: cleanup["worktreeOnDelete"].as_bool().unwrap_or(false),
            worktree_on_merge: cleanup["worktreeOnMerge"].as_bool().unwrap_or(false),
            worktree_unchanged: cleanup["worktreeUnchanged"].as_bool().unwrap_or(false),
        }
    }
}

/// The worktree rules T3 applies, as its `resolveWorktreeCleanup` gives them: a policy in
/// `worktreeCleanup` replaces the rules in `storageCleanup`, and mode off keeps only the guard.
fn effective_cleanup(settings: &Value) -> Value {
    let storage = &settings["storageCleanup"];
    let policy = &settings["worktreeCleanup"];
    match policy["mode"].as_str() {
        Some("custom") => policy["rules"].clone(),
        Some("off") => json!({
            "worktreeKeepWhen": storage["worktreeKeepWhen"],
            "worktreeAfterDays": null,
            "worktreeSettledAfterDays": null,
            "worktreeOnMerge": false,
            "worktreeOnDelete": false,
            "worktreeUnchanged": false,
        }),
        _ => storage.clone(),
    }
}

/// T3's cleanup age: null is off.
fn retention(days: &Value) -> Retention {
    days.as_u64()
        .and_then(|days| u32::try_from(days).ok())
        .map_or(Retention::Off, Retention::Days)
}

fn retention_t3(retention: Retention) -> Value {
    match retention {
        Retention::Off => Value::Null,
        Retention::Days(days) => json!(days),
    }
}

impl WritingStyle {
    fn from_t3(style: &Value) -> Self {
        Self {
            mode: serde_json::from_value(style["mode"].clone())
                .unwrap_or(WritingMode::RepoConventions),
            custom_instructions: style["customInstructions"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            follow_templates: style["followChangeRequestTemplates"]
                .as_bool()
                .unwrap_or(true),
        }
    }
}

impl HostSettingsPatch {
    /// T3's keys for the fields that are set.
    pub fn to_t3(&self) -> Value {
        let mut patch = Map::new();
        if let Some(on) = self.settle_on_merge {
            patch.insert("sidebarAutoSettleOnMerge".to_owned(), json!(on));
        }
        if let Some(after) = self.settle_after {
            let days = match after {
                SettleAfter::Off => Value::Null,
                SettleAfter::Days(days) => json!(days),
            };
            patch.insert("sidebarAutoSettleAfterDays".to_owned(), days);
        }
        if let Some(keep) = self.keep_pull_requests {
            patch.insert("sidebarAutoSettleKeepPullRequests".to_owned(), json!(keep));
        }
        if let Some(start) = self.start_from_remote {
            patch.insert("newWorktreesStartFromOrigin".to_owned(), json!(start));
        }
        let mut writing = Map::new();
        if let Some(mode) = self.writing.mode {
            writing.insert("mode".to_owned(), json!(mode));
        }
        if let Some(instructions) = &self.writing.custom_instructions {
            writing.insert("customInstructions".to_owned(), json!(instructions));
        }
        if let Some(follow) = self.writing.follow_templates {
            writing.insert("followChangeRequestTemplates".to_owned(), json!(follow));
        }
        if !writing.is_empty() {
            patch.insert(
                "sourceControlWritingStyle".to_owned(),
                Value::Object(writing),
            );
        }
        if let Some(presets) = &self.snooze_presets {
            patch.insert("snoozePresets".to_owned(), json!(presets));
        }
        if let Some(on) = self.auto_resume_limited_threads {
            patch.insert("autoResumeLimitedThreads".to_owned(), json!(on));
        }
        if let Some(on) = self.snooze_limited_threads {
            patch.insert("snoozeLimitedThreads".to_owned(), json!(on));
        }
        if let Some(directory) = &self.add_project_base_directory {
            patch.insert("addProjectBaseDirectory".to_owned(), json!(directory));
        }
        if let Some(on) = self.ghq_clone_layout {
            patch.insert("ghqCloneLayout".to_owned(), json!(on));
        }
        if let Some(instructions) = &self.thread_title_instructions {
            patch.insert("threadTitleInstructions".to_owned(), json!(instructions));
        }
        if let Some(directory) = &self.worktrees_directory {
            patch.insert("worktreesDirectory".to_owned(), json!(directory));
        }
        if let Some(submodules) = self.worktree_submodules {
            let value = match submodules {
                WorktreeSubmodules::Inherit => Value::Null,
                WorktreeSubmodules::Recursive => json!("recursive"),
                WorktreeSubmodules::TopLevel => json!("top-level"),
                WorktreeSubmodules::Skip => json!("none"),
            };
            patch.insert("worktreeSubmodules".to_owned(), value);
        }
        if let Some(mode) = self.branch_naming_mode {
            patch.insert("branchNamingMode".to_owned(), json!(mode));
        }
        if let Some(prefix) = &self.branch_name_prefix {
            patch.insert("branchNamePrefix".to_owned(), json!(prefix));
        }
        if let Some(instructions) = &self.branch_name_instructions {
            patch.insert("branchNameInstructions".to_owned(), json!(instructions));
        }
        let mut cleanup = Map::new();
        if let Some(keep) = self.worktree_keep_when {
            cleanup.insert("worktreeKeepWhen".to_owned(), json!(keep));
        }
        if let Some(after) = self.worktree_after {
            cleanup.insert("worktreeAfterDays".to_owned(), retention_t3(after));
        }
        if let Some(after) = self.worktree_settled_after {
            cleanup.insert("worktreeSettledAfterDays".to_owned(), retention_t3(after));
        }
        if let Some(on) = self.worktree_on_delete {
            cleanup.insert("worktreeOnDelete".to_owned(), json!(on));
        }
        if let Some(on) = self.worktree_on_merge {
            cleanup.insert("worktreeOnMerge".to_owned(), json!(on));
        }
        if let Some(on) = self.worktree_unchanged {
            cleanup.insert("worktreeUnchanged".to_owned(), json!(on));
        }
        if !cleanup.is_empty() {
            patch.insert("storageCleanup".to_owned(), Value::Object(cleanup));
        }
        Value::Object(patch)
    }
}
