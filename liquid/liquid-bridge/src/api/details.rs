use meta_harness_core::{Delivery, ScheduleKind};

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
    pub last_run_ms: Option<i64>,
    pub blocked_by_policy: Option<String>,
    pub delivery: Option<Delivery>,
}
