#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLocalServer {
    pub host: String,
    pub port: i64,
    pub url: String,
    pub process: Option<String>,
    pub pid: Option<i64>,
    pub terminal: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRepository {
    pub name: String,
    pub repository_path: String,
    pub cwd: String,
    pub branch: Option<String>,
    pub is_repository: bool,
    pub changed_files: i64,
    pub insertions: i64,
    pub deletions: i64,
    pub pull_request: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProjectScript {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub command: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeRunStatus {
    Never,
    Queued,
    Running,
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeScheduleKind {
    Interval,
    FixedTime,
    Once,
    Webhook,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSchedule {
    pub kind: BridgeScheduleKind,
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
    pub delivery: Option<BridgeDelivery>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeDelivery {
    Queue,
    SteerOrStart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeLineageRelation {
    ContextTransfer,
    Subagent,
    ParentAgent,
    Fork,
    ParentThread,
    SideChat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeLineageGroup {
    Related,
    Active,
    Previous,
    SideChats,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLineageRow {
    pub thread_id: String,
    pub relation: BridgeLineageRelation,
    pub group: BridgeLineageGroup,
    pub title: String,
    pub status: Option<String>,
    pub status_label: String,
    pub failed: bool,
    pub started_ms: Option<i64>,
    pub ended_ms: Option<i64>,
    pub merge_target: bool,
    pub stop_subagent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLineage {
    pub rows: Vec<BridgeLineageRow>,
    pub running: i64,
    pub side_chats_running: i64,
    pub can_disconnect: bool,
    pub merge_target_title: Option<String>,
    pub merge_ready: bool,
    pub can_merge: bool,
    pub subagents: Vec<BridgeSubagent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSubagentState {
    Queued,
    Running,
    Waiting,
    Done,
    Failed,
    Stopped,
    Idle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSubagentAsk {
    Approval,
    Input,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSubagent {
    pub key: String,
    pub depth: i64,
    pub thread_id: Option<String>,
    pub title: String,
    pub state: BridgeSubagentState,
    pub ask: Option<BridgeSubagentAsk>,
    pub children: i64,
    pub workflow: bool,
    pub phase: Option<String>,
    pub cached: bool,
    pub place: Option<String>,
    pub place_environment: Option<String>,
    pub place_thread: Option<String>,
    pub model: Option<String>,
    pub branch: Option<String>,
    pub detail: Option<String>,
    pub started_ms: Option<i64>,
    pub ended_ms: Option<i64>,
    pub updated_ms: Option<i64>,
    pub stop: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgePace {
    Ahead,
    On,
    Under,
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
    pub pace: Option<BridgePace>,
    pub window_left_percent: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeUsageLimits {
    pub notice: Option<String>,
    pub needs_access: bool,
    pub windows: Vec<BridgeUsageWindow>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BridgeHostResources {
    pub cpu_utilization: Option<f64>,
    pub cpu_count: i64,
    pub available_memory_bytes: i64,
    pub total_memory_bytes: i64,
    pub disk_free_bytes: Option<i64>,
    pub disk_total_bytes: Option<i64>,
}
