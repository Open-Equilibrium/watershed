use flutter_rust_bridge::frb;

use crate::api::attachments::BridgeAttachment;
use crate::api::events::{BridgeItem, BridgeRequest, BridgeUsage};
use crate::api::thread_tools::{BridgeInstructionSource, BridgeThreadTools};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSnapshot {
    pub sequence: i64,
    pub turns: Vec<BridgeTurn>,
    pub transcript: Vec<BridgeTranscriptItem>,
    pub requests: Vec<BridgeRequest>,
    pub handoff: Option<crate::api::handoff::BridgeHandoff>,
    pub tools: Option<BridgeThreadTools>,
    pub instructions: Vec<BridgeInstructionSource>,
    pub activity: crate::api::timeline::BridgeThreadActivity,
    pub earlier: Option<String>,
    pub start: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeEarlierItems {
    pub transcript: Vec<BridgeTranscriptItem>,
    pub earlier: Option<String>,
    pub start: Option<i64>,
    pub sequence: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeTurnStatus {
    Queued,
    Running,
    Completed,
    Aborted,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTurn {
    pub number: i64,
    pub status: BridgeTurnStatus,
    pub prompt: String,
    pub started_ms: Option<i64>,
    pub ended_ms: Option<i64>,
    pub files: i64,
    pub added: i64,
    pub removed: i64,
    pub checkpoint: bool,
    pub revertible: Option<BridgeRevertible>,
    #[frb(default = false)]
    pub repositories_changed: bool,
    pub retryable: bool,
    pub queued: Option<BridgeQueuedMessage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeRevertible {
    No,
    Chat,
    SharedFolder,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeQueuedSource {
    User,
    Routine,
    Agent,
    Host,
    Completion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeQueuedMessage {
    pub source: BridgeQueuedSource,
    pub routine: Option<String>,
    pub thread: Option<String>,
    pub environment: Option<String>,
    pub title: Option<String>,
    pub files: Vec<BridgeAttachment>,
    pub has_context: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTranscriptItem {
    pub item: BridgeItem,
    pub turn: i64,
    pub place: Option<i64>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeModelUsage {
    pub model: String,
    pub usage: BridgeUsage,
    pub responses: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeToolCalls {
    pub name: String,
    pub succeeded: i64,
    pub failed: i64,
    pub cancelled: i64,
    pub open: i64,
    pub duration_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTurnStatistics {
    pub number: i64,
    pub prompt: String,
    pub started_ms: Option<i64>,
    pub ended_ms: Option<i64>,
    pub models: Vec<BridgeModelUsage>,
    pub tool_ms: Option<i64>,
    pub failed: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeStatistics {
    pub models: Vec<BridgeModelUsage>,
    pub tools: Vec<BridgeToolCalls>,
    pub turns: Vec<BridgeTurnStatistics>,
    pub started_ms: Option<i64>,
    pub ended_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeContext {
    pub tokens: Option<i64>,
    pub window: i64,
    pub compacts_at: Option<i64>,
}
