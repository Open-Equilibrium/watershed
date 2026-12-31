use flutter_rust_bridge::frb;
use meta_harness_core::{
    BackgroundTask, ChatEventKind, ChatEventState, CompactFirst, FileOperation, HandoffRequest,
    PromptSuggestion, RunPhase, ThreadFailure, ToolAction, WorktreeSetup,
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
    pub background: Vec<BackgroundTask>,
    pub limit: Option<BridgeLimitPause>,
    pub suggestion: Option<PromptSuggestion>,
    pub compact_first: Option<CompactFirst>,
    pub setup: Option<WorktreeSetup>,
    pub failure: Option<ThreadFailure>,
}
