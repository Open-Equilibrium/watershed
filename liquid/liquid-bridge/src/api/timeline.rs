use flutter_rust_bridge::frb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeToolAction {
    Other,
    Read,
    Edit,
    Command,
    FileSearch,
    CodeSearch,
    WebSearch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeFileOperation {
    Create,
    Edit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeToolUse {
    pub action: BridgeToolAction,
    pub files: Vec<String>,
    pub operation: Option<BridgeFileOperation>,
    pub label: Option<String>,
    pub program: Option<String>,
    pub tool: Option<String>,
    pub act: Option<String>,
    pub source: Option<String>,
    pub integration: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeChatEventKind {
    Other,
    Compaction,
    Interrupted,
    Handoff,
    Fork,
    ForkedFrom,
    ThreadCreated,
    Subagent,
    Notification,
    Questions,
    HandoffRequest,
    LinkRequest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHandoffRequest {
    pub id: String,
    pub environment: Option<String>,
    pub project: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeChatEventState {
    Queued,
    Running,
    Waiting,
    Idle,
    Completed,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeChatEvent {
    pub kind: BridgeChatEventKind,
    pub state: BridgeChatEventState,
    pub title: Option<String>,
    pub note: Option<String>,
    pub thread: Option<String>,
    pub tokens_before: Option<i64>,
    pub tokens_after: Option<i64>,
    pub from: Vec<String>,
    pub to: Option<String>,
    pub source: Option<String>,
    pub request: Option<BridgeHandoffRequest>,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMediaSize {
    pub source: String,
    pub width: i64,
    pub height: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeRunPhase {
    PreparingWorktree,
    Compacting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeBackgroundKind {
    Subagent,
    Command,
    Monitor,
    Task,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeBackgroundTask {
    pub id: String,
    pub kind: BridgeBackgroundKind,
    pub label: Option<String>,
    pub progress: Option<String>,
    pub thread: Option<String>,
    pub awaited: bool,
    pub needs_you: bool,
    pub started_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLimitPause {
    pub reset_ms: Option<i64>,
    pub schedulable: bool,
    pub resumes_ms: Option<i64>,
    pub snoozed: bool,
    pub items: Vec<i64>,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeThreadActivity {
    pub phase: Option<BridgeRunPhase>,
    pub background: Vec<BridgeBackgroundTask>,
    pub limit: Option<BridgeLimitPause>,
    pub suggestion: Option<BridgePromptSuggestion>,
    pub compact_first: Option<BridgeCompactFirst>,
    pub setup: Option<BridgeWorktreeSetup>,
    pub failure: Option<BridgeThreadFailure>,
    #[frb(default = 0)]
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePromptSuggestion {
    pub run: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeCompactFirst {
    pub tokens: i64,
    pub from_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeThreadFailure {
    pub message: String,
    pub detail: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSetupPhase {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSetupStageKind {
    CheckProject,
    Fetch,
    Checkout,
    Submodules,
    Script,
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSetupStatus {
    Pending,
    Running,
    Done,
    Skipped,
    Warning,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSetupScript {
    pub name: String,
    pub command: String,
    pub terminal: String,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSetupStage {
    pub kind: BridgeSetupStageKind,
    pub status: BridgeSetupStatus,
    pub started_ms: Option<i64>,
    pub ended_ms: Option<i64>,
    pub percent: Option<u32>,
    pub detail: Option<String>,
    #[frb(default = "const []")]
    pub tail: Vec<String>,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorktreeSetup {
    pub phase: BridgeSetupPhase,
    pub started_ms: Option<i64>,
    pub ended_ms: Option<i64>,
    pub branch: Option<String>,
    pub base: Option<String>,
    pub worktree: Option<String>,
    pub script: Option<BridgeSetupScript>,
    pub stages: Vec<BridgeSetupStage>,
    pub error: Option<String>,
    #[frb(default = false)]
    pub handed_off: bool,
}
