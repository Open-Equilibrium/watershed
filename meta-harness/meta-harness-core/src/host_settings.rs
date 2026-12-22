use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettleAfter {
    Off,
    Days(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WritingMode {
    RepoConventions,
    ConventionalCommits,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WritingStyle {
    pub mode: WritingMode,
    pub custom_instructions: String,
    pub follow_templates: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WritingStylePatch {
    pub mode: Option<WritingMode>,
    pub custom_instructions: Option<String>,
    pub follow_templates: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeSubmodules {
    Inherit,
    Recursive,
    TopLevel,
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchNamingMode {
    Static,
    Semantic,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeepWhen {
    AnyLocalFiles,
    UncommittedChanges,
    TrackedChanges,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultMergeMethod {
    #[default]
    LastSelected,
    Merge,
    Squash,
    Rebase,
}

const BALANCED_GIT_FETCH_MS: u64 = 30_000;

pub type Retention = SettleAfter;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SnoozePreset {
    After { minutes: u32 },
    At { day: SnoozeDay, time: String },
}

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
    pub worktree_policy_overrides: bool,
    pub workflows: bool,
    #[serde(default)]
    pub auto_update_providers: bool,
    #[serde(default)]
    pub merge_method: DefaultMergeMethod,
    #[serde(default)]
    pub remove_agent_credits: bool,
    #[serde(default)]
    pub git_fetch_seconds: u32,
    #[serde(default)]
    pub continue_after_restarts: bool,
    #[serde(default)]
    pub keep_awake: bool,
    #[serde(default)]
    pub suggest_prompts: bool,
}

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
    pub workflows: Option<bool>,
    #[serde(default)]
    pub auto_update_providers: Option<bool>,
    pub merge_method: Option<DefaultMergeMethod>,
    pub remove_agent_credits: Option<bool>,
    pub git_fetch_seconds: Option<u32>,
    pub continue_after_restarts: Option<bool>,
    pub keep_awake: Option<bool>,
    #[serde(default)]
    pub suggest_prompts: Option<bool>,
}

fn flag(value: &Value, default: bool) -> bool {
    value.as_bool().unwrap_or(default)
}

fn text(value: &Value, default: &str) -> String {
    value.as_str().unwrap_or(default).to_owned()
}

fn parse<T: serde::de::DeserializeOwned>(value: &Value, default: T) -> T {
    serde_json::from_value(value.clone()).unwrap_or(default)
}

fn days(value: &Value) -> SettleAfter {
    value
        .as_u64()
        .and_then(|days| u32::try_from(days).ok())
        .map_or(SettleAfter::Off, SettleAfter::Days)
}

fn days_t3(days: SettleAfter) -> Value {
    match days {
        SettleAfter::Off => Value::Null,
        SettleAfter::Days(days) => json!(days),
    }
}

impl HostSettings {
    pub fn from_t3(settings: &Value) -> Self {
        let cleanup = &effective_cleanup(settings);
        let style = &settings["sourceControlWritingStyle"];
        Self {
            settle_on_merge: flag(&settings["sidebarAutoSettleOnMerge"], true),
            settle_after: days(&settings["sidebarAutoSettleAfterDays"]),
            keep_pull_requests: flag(&settings["sidebarAutoSettleKeepPullRequests"], false),
            start_from_remote: flag(&settings["newWorktreesStartFromOrigin"], true),
            writing: WritingStyle {
                mode: parse(&style["mode"], WritingMode::RepoConventions),
                custom_instructions: text(&style["customInstructions"], ""),
                follow_templates: flag(&style["followChangeRequestTemplates"], true),
            },
            snooze_presets: settings["snoozePresets"].as_array().map_or_else(
                default_snooze_presets,
                |presets| {
                    presets
                        .iter()
                        .filter_map(|preset| serde_json::from_value(preset.clone()).ok())
                        .collect()
                },
            ),
            auto_resume_limited_threads: flag(&settings["autoResumeLimitedThreads"], false),
            snooze_limited_threads: flag(&settings["snoozeLimitedThreads"], false),
            add_project_base_directory: text(&settings["addProjectBaseDirectory"], ""),
            ghq_clone_layout: flag(&settings["ghqCloneLayout"], false),
            thread_title_instructions: text(&settings["threadTitleInstructions"], ""),
            worktrees_directory: text(&settings["worktreesDirectory"], ""),
            worktree_submodules: match settings["worktreeSubmodules"].as_str() {
                Some("recursive") => WorktreeSubmodules::Recursive,
                Some("top-level") => WorktreeSubmodules::TopLevel,
                Some("none") => WorktreeSubmodules::Skip,
                _ => WorktreeSubmodules::Inherit,
            },
            branch_naming_mode: parse(&settings["branchNamingMode"], BranchNamingMode::Static),
            branch_name_prefix: text(&settings["branchNamePrefix"], "t3"),
            branch_name_instructions: text(&settings["branchNameInstructions"], ""),
            worktree_keep_when: parse(&cleanup["worktreeKeepWhen"], KeepWhen::UncommittedChanges),
            worktree_after: days(&cleanup["worktreeAfterDays"]),
            worktree_settled_after: days(&cleanup["worktreeSettledAfterDays"]),
            worktree_on_delete: flag(&cleanup["worktreeOnDelete"], false),
            worktree_on_merge: flag(&cleanup["worktreeOnMerge"], false),
            worktree_unchanged: flag(&cleanup["worktreeUnchanged"], false),
            worktree_policy_overrides: matches!(
                settings["worktreeCleanup"]["mode"].as_str(),
                Some("custom" | "off")
            ),
            workflows: flag(&settings["workflowsEnabled"], false),
            auto_update_providers: flag(&settings["autoUpdateProviders"], false),
            merge_method: parse(
                &settings["pullRequestMergeMethod"],
                DefaultMergeMethod::LastSelected,
            ),
            remove_agent_credits: flag(&settings["removeAgentCreditsOnMerge"], false),
            git_fetch_seconds: git_fetch_seconds(settings),
            continue_after_restarts: flag(&settings["continueThreadsAfterServerUpdate"], true),
            keep_awake: flag(&settings["keepAwakeWhileAgentsWork"], true),
            suggest_prompts: flag(&settings["promptSuggestionsEnabled"], false),
        }
    }
}

fn git_fetch_seconds(settings: &Value) -> u32 {
    let activity = &settings["backgroundActivity"];
    let own = &activity["overrides"]["automaticGitFetchInterval"];
    let custom = activity["profile"] == "custom";
    let profile = &activity[if custom { "baseProfile" } else { "profile" }];
    let milliseconds = match profile.as_str() {
        _ if custom && own.is_number() => own.as_f64(),
        Some("performance") => Some(15_000.0),
        Some("battery-saver") => Some(0.0),
        _ if custom => None,
        _ => settings["automaticGitFetchInterval"].as_f64(),
    };
    let interval = milliseconds.map_or(
        Duration::from_millis(BALANCED_GIT_FETCH_MS),
        |milliseconds| Duration::from_secs_f64((milliseconds / 1000.0).clamp(0.0, 1e9)),
    );
    u32::try_from(interval.as_millis().div_ceil(1000)).unwrap_or(u32::MAX)
}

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

fn some<T: Serialize>(value: &Option<T>) -> Option<Value> {
    value.as_ref().map(|value| json!(value))
}

fn object(fields: impl IntoIterator<Item = (&'static str, Option<Value>)>) -> Map<String, Value> {
    fields
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key.to_owned(), value)))
        .collect()
}

impl HostSettingsPatch {
    pub fn to_t3(&self) -> Value {
        let writing = &self.writing;
        let writing = object([
            ("mode", some(&writing.mode)),
            ("customInstructions", some(&writing.custom_instructions)),
            (
                "followChangeRequestTemplates",
                some(&writing.follow_templates),
            ),
        ]);
        let cleanup = object([
            ("worktreeKeepWhen", some(&self.worktree_keep_when)),
            ("worktreeAfterDays", self.worktree_after.map(days_t3)),
            (
                "worktreeSettledAfterDays",
                self.worktree_settled_after.map(days_t3),
            ),
            ("worktreeOnDelete", some(&self.worktree_on_delete)),
            ("worktreeOnMerge", some(&self.worktree_on_merge)),
            ("worktreeUnchanged", some(&self.worktree_unchanged)),
        ]);
        let submodules = self.worktree_submodules.map(|submodules| match submodules {
            WorktreeSubmodules::Inherit => Value::Null,
            WorktreeSubmodules::Recursive => json!("recursive"),
            WorktreeSubmodules::TopLevel => json!("top-level"),
            WorktreeSubmodules::Skip => json!("none"),
        });
        let merge_method = self.merge_method.map(|method| match method {
            DefaultMergeMethod::LastSelected => Value::Null,
            method => json!(method),
        });
        let git_fetch = self
            .git_fetch_seconds
            .map(|seconds| json!(u64::from(seconds) * 1000));
        let nested = |map: Map<String, Value>| (!map.is_empty()).then_some(Value::Object(map));
        Value::Object(object([
            ("sidebarAutoSettleOnMerge", some(&self.settle_on_merge)),
            ("sidebarAutoSettleAfterDays", self.settle_after.map(days_t3)),
            (
                "sidebarAutoSettleKeepPullRequests",
                some(&self.keep_pull_requests),
            ),
            ("newWorktreesStartFromOrigin", some(&self.start_from_remote)),
            ("sourceControlWritingStyle", nested(writing)),
            ("snoozePresets", some(&self.snooze_presets)),
            (
                "autoResumeLimitedThreads",
                some(&self.auto_resume_limited_threads),
            ),
            ("workflowsEnabled", some(&self.workflows)),
            ("autoUpdateProviders", some(&self.auto_update_providers)),
            ("promptSuggestionsEnabled", some(&self.suggest_prompts)),
            ("snoozeLimitedThreads", some(&self.snooze_limited_threads)),
            (
                "addProjectBaseDirectory",
                some(&self.add_project_base_directory),
            ),
            ("ghqCloneLayout", some(&self.ghq_clone_layout)),
            (
                "threadTitleInstructions",
                some(&self.thread_title_instructions),
            ),
            ("worktreesDirectory", some(&self.worktrees_directory)),
            ("worktreeSubmodules", submodules),
            ("branchNamingMode", some(&self.branch_naming_mode)),
            ("branchNamePrefix", some(&self.branch_name_prefix)),
            (
                "branchNameInstructions",
                some(&self.branch_name_instructions),
            ),
            ("storageCleanup", nested(cleanup)),
            ("pullRequestMergeMethod", merge_method),
            (
                "removeAgentCreditsOnMerge",
                some(&self.remove_agent_credits),
            ),
            ("automaticGitFetchInterval", git_fetch),
            (
                "continueThreadsAfterServerUpdate",
                some(&self.continue_after_restarts),
            ),
            ("keepAwakeWhileAgentsWork", some(&self.keep_awake)),
        ]))
    }
}
