use flutter_rust_bridge::frb;

use crate::api::attachments::BridgeAttachment;
use crate::api::diff_lines::BridgeDiffLines;
use crate::api::thread::{BridgeSnapshot, BridgeTurn};
use crate::api::timeline::{BridgeChatEvent, BridgeMediaSize, BridgeThreadActivity, BridgeToolUse};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeEventKind {
    TurnStarted,
    TurnCompleted,
    TurnAborted,
    TurnsChanged,
    ThreadChanged,
    ActivityChanged,
    AgentChanged,
    ThreadsChanged,
    RolledBack,
    ItemStarted,
    ContentDelta,
    ItemUpdated,
    ItemCompleted,
    ModelRequestCompleted,
    RequestOpened,
    RequestResolved,
    FellBehind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeEvent {
    pub kind: BridgeEventKind,
    pub sequence: i64,
    pub turn: Option<i64>,
    pub place: Option<i64>,
    pub item: Option<BridgeItem>,
    pub text: Option<String>,
    pub usage: Option<BridgeUsage>,
    pub request: Option<BridgeRequest>,
    pub request_id: Option<String>,
    pub activity: Option<BridgeThreadActivity>,
    pub turns: Vec<BridgeTurn>,
    pub turn_order: Option<Vec<u32>>,
    pub snapshot: Option<BridgeSnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeItemKind {
    UserMessage,
    AssistantMessage,
    Reasoning,
    CommandExecution,
    FileChange,
    DynamicToolCall,
    Error,
    TaskList,
    ProposedPlan,
    ApprovalRequest,
    SystemNotice,
    Event,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeItem {
    pub id: i64,
    pub kind: BridgeItemKind,
    pub tool: Option<String>,
    pub target: Option<String>,
    pub ended: bool,
    pub failed: bool,
    pub stopped: bool,
    pub declined: bool,
    pub request_id: Option<String>,
    pub message_id: Option<String>,
    pub duration_ms: Option<i64>,
    pub at_ms: Option<i64>,
    pub used: Option<BridgeToolUse>,
    pub event: Option<BridgeChatEvent>,
    pub files: Vec<BridgeAttachment>,
    pub sizes: Vec<BridgeMediaSize>,
    #[frb(default = false)]
    pub fresh_session: bool,
    pub steps: Vec<BridgeTaskStep>,
    pub routine: Option<String>,
    pub opening: BridgeOpening,
    pub render: Option<BridgeHtmlRender>,
    pub sent: Option<String>,
    pub steer: Option<BridgeSteer>,
    pub warning: bool,
    pub mcp_sign_in: Option<BridgeMcpSignIn>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMcpSignIn {
    pub server: String,
    pub requested: bool,
    pub at_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeSteer {
    pub waiting: bool,
    pub promoted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHtmlRender {
    pub attachment_id: String,
    pub title: String,
    pub height: i64,
    pub heights: Vec<BridgeRenderHeight>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeRenderHeight {
    pub width: i64,
    pub height: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeOpening {
    None,
    Start,
    Handoff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTaskStep {
    pub text: String,
    pub status: BridgeStepStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeStepStatus {
    Pending,
    Running,
    Completed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BridgeUsage {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub reasoning: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRequest {
    pub id: String,
    pub turn: i64,
    pub approval: Option<BridgeApproval>,
    pub questions: Vec<BridgeQuestion>,
    pub secret: Option<BridgeSecretRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSecretRequest {
    pub label: String,
    pub reason: String,
    pub url: Option<String>,
    pub file: bool,
    pub fields: Vec<BridgeSecretField>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSecretField {
    pub name: String,
    pub label: String,
    pub placeholder: Option<String>,
    pub secret: bool,
    pub optional: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeApproval {
    pub kind: String,
    pub prompt: String,
    pub reason: Option<String>,
    pub options: Vec<BridgeApprovalOption>,
}

#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeApprovalOption {
    pub decision: String,
    pub label: String,
    pub warning: Option<String>,
    #[frb(default = false)]
    pub for_project: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeQuestion {
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<String>,
    pub descriptions: Vec<String>,
    pub multi_select: bool,
    pub custom: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeChangeStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDiffSection {
    pub repository_path: Option<String>,
    pub name: String,
    pub folder: String,
    pub files: Vec<BridgeFileChange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFileChange {
    pub path: String,
    pub previous_path: Option<String>,
    pub shown: String,
    pub status: BridgeChangeStatus,
    pub added: i64,
    pub removed: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTurnDiff {
    pub sections: Vec<BridgeDiffSection>,
    pub incomplete: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeDiffKind {
    WorkingTree,
    Branch,
    Commit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDiffSource {
    pub kind: BridgeDiffKind,
    pub reference: Option<String>,
    pub merge_base: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDiffFiles {
    pub files: Vec<BridgeFileChange>,
    pub source: BridgeDiffSource,
    pub incomplete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFilePatch {
    pub lines: BridgeDiffLines,
    pub cut: bool,
}
