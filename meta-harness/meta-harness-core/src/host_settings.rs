//! The T3 server settings that Liquid shows under Threads and Worktrees. Each is T3's own setting,
//! read and written through T3's settings RPC; no other key is read or written.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// T3's `sidebarAutoSettleAfterDays`: settle after this many days without activity, or never.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettleAfter {
    Off,
    Days(u32),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostSettings {
    pub settle_on_merge: bool,
    pub settle_after: SettleAfter,
    pub keep_pull_requests: bool,
    pub start_from_remote: bool,
}

/// The settings to change; a field left `None` keeps T3's value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostSettingsPatch {
    pub settle_on_merge: Option<bool>,
    pub settle_after: Option<SettleAfter>,
    pub keep_pull_requests: Option<bool>,
    pub start_from_remote: Option<bool>,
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
        Value::Object(patch)
    }
}
