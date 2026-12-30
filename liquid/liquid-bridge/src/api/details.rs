use meta_harness_core::{Delivery, Pace, ScheduleKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLocalServer {
    pub host: String,
    pub port: i64,
    pub url: String,
    pub process: Option<String>,
    pub pid: Option<i64>,
    pub terminal: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeRunStatus {
    Never,
    Queued,
    Running,
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSchedule {
    pub kind: ScheduleKind,
    pub every_ms: Option<i64>,
    pub time_of_day: Option<String>,
    pub weekdays: Vec<i64>,
    pub run_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAutomation {
    pub id: String,
    pub created_at: String,
    pub title: String,
    pub schedule: BridgeSchedule,
    pub enabled: bool,
    pub next_run_ms: Option<i64>,
    pub last_run: BridgeRunStatus,
    pub blocked_by_policy: Option<String>,
    pub delivery: Option<Delivery>,
}

#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsageWindow {
    #[frb(default = "")]
    pub id: String,
    #[frb(default = "")]
    pub kind: String,
    #[frb(default = 0)]
    pub used_percent: f64,
    pub duration_mins: Option<i64>,
    pub window_end_ms: Option<i64>,
    pub label: String,
    pub remaining_percent: i64,
    pub resets_at_ms: Option<i64>,
    pub pace: Option<Pace>,
    pub window_left_percent: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsageLimits {
    pub notice: Option<String>,
    pub needs_access: bool,
    pub windows: Vec<BridgeUsageWindow>,
}
