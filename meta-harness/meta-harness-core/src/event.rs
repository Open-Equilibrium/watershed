#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TurnId(pub u64);

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ItemId(pub u64);

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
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
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum ItemDetail {
    None,
    Tool { name: String, target: String },
    Tasks { steps: Vec<TaskStep> },
    Routine { task: String },
    Opening { handoff: bool },
    Message { message_id: String },
    HtmlRender(HtmlRender),
    Sent { text: String },
    Request { request: RequestId },
    Steer { waiting: bool, promoted: bool },
    Notice { warning: bool },
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct HtmlRender {
    pub attachment_id: String,
    pub title: String,
    pub height: u32,
    pub heights: Vec<(u32, u32)>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TaskStep {
    pub text: String,
    pub status: StepStatus,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    Pending,
    Running,
    Completed,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub reasoning: u64,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RequestId(pub String);

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PendingRequest {
    pub id: RequestId,
    pub turn: TurnId,
    pub request: Request,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Approval {
        kind: String,
        prompt: String,
        reason: Option<String>,
        options: Vec<ApprovalOption>,
    },
    Questions(Vec<Question>),
    Secret(SecretRequest),
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SecretRequest {
    pub label: String,
    pub reason: String,
    pub url: Option<String>,
    pub file: bool,
    pub fields: Vec<SecretField>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SecretField {
    pub name: String,
    pub label: String,
    pub placeholder: Option<String>,
    pub secret: bool,
    #[serde(default)]
    pub optional: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub(crate) fn trimmed(&self) -> &str {
        self.0.trim()
    }

    pub(crate) fn text(&self) -> &str {
        &self.0
    }
}

impl From<String> for Secret {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ApprovalOption {
    pub decision: String,
    pub label: String,
    pub warning: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<(String, String)>,
    pub multi_select: bool,
    pub custom: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemStatus {
    Completed,
    Failed,
    Stopped,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum AgentEvent {
    TurnStarted {
        turn: TurnId,
    },
    TurnCompleted {
        turn: TurnId,
        checkpoint: Option<String>,
    },
    TurnAborted {
        turn: TurnId,
        checkpoint: Option<String>,
    },
    RequestOpened {
        request: PendingRequest,
    },
    RequestResolved {
        request: RequestId,
    },
    RolledBack,
    TurnsChanged,
    ThreadChanged,
    AgentChanged,
    ItemStarted {
        turn: TurnId,
        item: ItemId,
        kind: ItemKind,
        detail: ItemDetail,
    },
    ContentDelta {
        item: ItemId,
        delta: String,
    },
    ItemUpdated {
        item: ItemId,
        detail: ItemDetail,
    },
    ItemCompleted {
        turn: TurnId,
        item: ItemId,
        kind: ItemKind,
        text: String,
        status: ItemStatus,
        duration_ms: Option<u64>,
    },
    ModelRequestCompleted {
        turn: TurnId,
        usage: Usage,
    },
}
