use flutter_rust_bridge::frb;
use meta_harness_core::{
    BackgroundKind, ChatEventKind, ChatEventState, CompactFirst, FileOperation, HandoffRequest,
    RunPhase, SetupPhase, SetupStageKind, SetupStatus, ToolAction,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeToolUse {
    pub action: ToolAction,
    pub files: Vec<String>,
    pub operation: Option<FileOperation>,
    pub label: Option<String>,
    pub program: Option<String>,
    pub tool: Option<String>,
    pub act: Option<String>,
    pub source: Option<String>,
    pub integration: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeChatEvent {
    pub kind: ChatEventKind,
    pub state: ChatEventState,
    pub title: Option<String>,
    pub note: Option<String>,
    pub thread: Option<String>,
    pub tokens_before: Option<i64>,
    pub tokens_after: Option<i64>,
    pub from: Vec<String>,
    pub to: Option<String>,
    pub source: Option<String>,
    pub request: Option<HandoffRequest>,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeBackgroundTask {
    pub id: String,
    pub kind: BackgroundKind,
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
    pub phase: Option<RunPhase>,
    pub background: Vec<BridgeBackgroundTask>,
    pub limit: Option<BridgeLimitPause>,
    pub suggestion: Option<BridgePromptSuggestion>,
    pub compact_first: Option<CompactFirst>,
    pub setup: Option<BridgeWorktreeSetup>,
    pub failure: Option<BridgeThreadFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePromptSuggestion {
    pub run: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeThreadFailure {
    pub message: String,
    pub detail: Option<String>,
    pub source: String,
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
    pub kind: SetupStageKind,
    pub status: SetupStatus,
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
    pub phase: SetupPhase,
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
