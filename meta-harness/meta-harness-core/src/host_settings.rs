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
}

impl HostSettings {
    /// Reads T3's settings object; a key T3 does not send takes T3's default.
    pub fn from_t3(settings: &Value) -> Self {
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
        }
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
        Value::Object(patch)
    }
}
