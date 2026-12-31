use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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

const BALANCED_GIT_FETCH_SECONDS: u32 = 30;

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

fn default_snooze_presets() -> Vec<SnoozePreset> {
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

trait Setting: Serialize + DeserializeOwned {
    fn read(value: &Value) -> Option<Self> {
        serde_json::from_value(value.clone()).ok()
    }

    fn written(&self) -> Value {
        json!(self)
    }
}

impl Setting for bool {}
impl Setting for u32 {}
impl Setting for String {}
impl Setting for WritingMode {}
impl Setting for BranchNamingMode {}
impl Setting for KeepWhen {}

impl Setting for SettleAfter {
    fn read(value: &Value) -> Option<Self> {
        u32::read(value).map(Self::Days)
    }

    fn written(&self) -> Value {
        match self {
            Self::Off => Value::Null,
            Self::Days(days) => json!(days),
        }
    }
}

impl Setting for WorktreeSubmodules {
    fn read(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "recursive" => Some(Self::Recursive),
            "top-level" => Some(Self::TopLevel),
            "none" => Some(Self::Skip),
            _ => None,
        }
    }

    fn written(&self) -> Value {
        match self {
            Self::Inherit => Value::Null,
            Self::Recursive => json!("recursive"),
            Self::TopLevel => json!("top-level"),
            Self::Skip => json!("none"),
        }
    }
}

impl Setting for DefaultMergeMethod {
    fn written(&self) -> Value {
        match self {
            Self::LastSelected => Value::Null,
            method => json!(method),
        }
    }
}

impl Setting for Vec<SnoozePreset> {
    fn read(value: &Value) -> Option<Self> {
        let presets = value.as_array()?.iter();
        let known = presets.filter_map(|preset| serde_json::from_value(preset.clone()).ok());
        Some(known.collect())
    }
}

macro_rules! settings {
    (
        $settings:ident, $patch:ident
        $(, part $part:ident: $part_settings:ident, $part_patch:ident)*
        $(, only_read $shown:ident: $shown_kind:ty = $shown_usual:expr, $shown_path:literal)*;
        $($field:ident: $kind:ty = $usual:expr, $path:literal;)*
    ) => {
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        pub struct $settings {
            $(pub $part: $part_settings,)*
            $(pub $shown: $shown_kind,)*
            $(pub $field: $kind,)*
        }

        #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
        pub struct $patch {
            $(pub $part: $part_patch,)*
            $(pub $field: Option<$kind>,)*
        }

        impl $settings {
            fn read(settings: &Value) -> Self {
                Self {
                    $($part: $part_settings::read(settings),)*
                    $($shown: Setting::read(at(settings, $shown_path)).unwrap_or($shown_usual),)*
                    $($field: Setting::read(at(settings, $path)).unwrap_or($usual),)*
                }
            }
        }

        impl $patch {
            fn write(&self, settings: &mut Value) {
                $(self.$part.write(settings);)*
                $(if let Some(value) = &self.$field {
                    *place(settings, $path) = value.written();
                })*
            }
        }
    };
}

settings! {
    WritingStyle, WritingStylePatch;
    mode: WritingMode = WritingMode::RepoConventions, "sourceControlWritingStyle/mode";
    custom_instructions: String = String::new(), "sourceControlWritingStyle/customInstructions";
    follow_templates: bool = true, "sourceControlWritingStyle/followChangeRequestTemplates";
}

settings! {
    HostSettings, HostSettingsPatch,
    part writing: WritingStyle, WritingStylePatch,
    only_read worktree_policy_overrides: bool = false, "worktreeCleanup/overrides";
    settle_on_merge: bool = true, "sidebarAutoSettleOnMerge";
    settle_after: SettleAfter = SettleAfter::Off, "sidebarAutoSettleAfterDays";
    keep_pull_requests: bool = false, "sidebarAutoSettleKeepPullRequests";
    start_from_remote: bool = true, "newWorktreesStartFromOrigin";
    snooze_presets: Vec<SnoozePreset> = default_snooze_presets(), "snoozePresets";
    auto_resume_limited_threads: bool = false, "autoResumeLimitedThreads";
    snooze_limited_threads: bool = false, "snoozeLimitedThreads";
    add_project_base_directory: String = String::new(), "addProjectBaseDirectory";
    ghq_clone_layout: bool = false, "ghqCloneLayout";
    thread_title_instructions: String = String::new(), "threadTitleInstructions";
    worktrees_directory: String = String::new(), "worktreesDirectory";
    worktree_submodules: WorktreeSubmodules = WorktreeSubmodules::Inherit, "worktreeSubmodules";
    branch_naming_mode: BranchNamingMode = BranchNamingMode::Static, "branchNamingMode";
    branch_name_prefix: String = "t3".to_owned(), "branchNamePrefix";
    branch_name_instructions: String = String::new(), "branchNameInstructions";
    worktree_keep_when: KeepWhen = KeepWhen::UncommittedChanges, "storageCleanup/worktreeKeepWhen";
    worktree_after: Retention = Retention::Off, "storageCleanup/worktreeAfterDays";
    worktree_settled_after: Retention = Retention::Off, "storageCleanup/worktreeSettledAfterDays";
    worktree_on_delete: bool = false, "storageCleanup/worktreeOnDelete";
    worktree_on_merge: bool = false, "storageCleanup/worktreeOnMerge";
    worktree_unchanged: bool = false, "storageCleanup/worktreeUnchanged";
    workflows: bool = false, "workflowsEnabled";
    auto_update_providers: bool = false, "autoUpdateProviders";
    merge_method: DefaultMergeMethod = DefaultMergeMethod::LastSelected, "pullRequestMergeMethod";
    remove_agent_credits: bool = false, "removeAgentCreditsOnMerge";
    git_fetch_seconds: u32 = BALANCED_GIT_FETCH_SECONDS, "automaticGitFetchInterval";
    continue_after_restarts: bool = true, "continueThreadsAfterServerUpdate";
    keep_awake: bool = true, "keepAwakeWhileAgentsWork";
    suggest_prompts: bool = false, "promptSuggestionsEnabled";
    review_guides: bool = false, "reviewGuidesEnabled";
}

impl HostSettings {
    pub fn t3_defaults() -> Self {
        Self::from_t3(&json!({
            "sidebarAutoSettleAfterDays": 7,
            "promptSuggestionsEnabled": true,
        }))
    }

    pub fn from_t3(settings: &Value) -> Self {
        let mode = &settings["worktreeCleanup"]["mode"];
        let mut applied = settings.as_object().cloned().unwrap_or_default();
        applied.extend([
            ("storageCleanup".to_owned(), effective_cleanup(settings)),
            (
                "worktreeCleanup".to_owned(),
                json!({"overrides": *mode == "custom" || *mode == "off"}),
            ),
            (
                "automaticGitFetchInterval".to_owned(),
                json!(git_fetch_seconds(settings)),
            ),
        ]);
        Self::read(&Value::Object(applied))
    }
}

impl HostSettingsPatch {
    pub fn to_t3(&self) -> Value {
        let mut settings = json!({});
        self.write(&mut settings);
        if let Some(seconds) = self.git_fetch_seconds {
            settings["automaticGitFetchInterval"] = json!(u64::from(seconds) * 1000);
        }
        settings
    }
}

fn at<'a>(settings: &'a Value, path: &str) -> &'a Value {
    path.split('/').fold(settings, |value, key| &value[key])
}

fn place<'a>(settings: &'a mut Value, path: &str) -> &'a mut Value {
    path.split('/').fold(settings, |value, key| &mut value[key])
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
    milliseconds.map_or(BALANCED_GIT_FETCH_SECONDS, |milliseconds| {
        let interval = Duration::from_secs_f64((milliseconds / 1000.0).clamp(0.0, 1e9));
        u32::try_from(interval.as_millis().div_ceil(1000)).unwrap_or(u32::MAX)
    })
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
