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
    Event,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum ItemDetail {
    None,
    Tool {
        name: String,
        target: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        used: Option<Box<ToolUse>>,
    },
    Event(Box<ChatEvent>),
    Tasks {
        steps: Vec<TaskStep>,
    },
    Routine {
        task: String,
    },
    Opening {
        handoff: bool,
    },
    Message {
        message_id: String,
    },
    HtmlRender(HtmlRender),
    Sent {
        text: String,
    },
    Request {
        request: RequestId,
    },
    Steer {
        waiting: bool,
        promoted: bool,
    },
    Notice {
        warning: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sign_in: Option<McpSignIn>,
    },
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct McpSignIn {
    pub server: String,
    pub requested: bool,
    pub at_ms: Option<u64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Attached {
    pub files: Vec<crate::Attachment>,
    pub sizes: Vec<MediaSize>,
    pub fresh_session: bool,
}

impl Attached {
    pub(crate) fn is_empty(&self) -> bool {
        self.files.is_empty() && self.sizes.is_empty() && !self.fresh_session
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct MediaSize {
    pub source: String,
    pub width: u32,
    pub height: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ToolAction {
    #[default]
    Other,
    Read,
    Edit,
    Command,
    FileSearch,
    CodeSearch,
    WebSearch,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileOperation {
    Create,
    Edit,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ToolUse {
    pub action: ToolAction,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<FileOperation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub act: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub integration: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ChatEventKind {
    #[default]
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

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ChatEventState {
    Queued,
    Running,
    Waiting,
    Idle,
    #[default]
    Completed,
    Failed,
    Stopped,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ChatEvent {
    pub kind: ChatEventKind,
    pub state: ChatEventState,
    pub title: Option<String>,
    pub note: Option<String>,
    pub thread: Option<String>,
    pub tokens: Option<(u64, u64)>,
    pub from: Vec<String>,
    pub to: Option<String>,
    pub source: Option<String>,
    pub request: Option<HandoffRequest>,
    pub link: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct HandoffRequest {
    pub id: String,
    pub environment: Option<String>,
    pub project: Option<String>,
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

#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Eq)]
#[serde(transparent)]
pub struct Secret(String);

impl std::ops::Deref for Secret {
    type Target = str;

    fn deref(&self) -> &str {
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

impl ApprovalOption {
    pub fn for_project(&self) -> bool {
        self.scope.as_deref() == Some("project")
    }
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
    Declined,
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
    TurnsChanged {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        turns: Vec<crate::Turn>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        order: Option<Vec<u64>>,
    },
    ThreadChanged,
    ActivityChanged {
        activity: Box<crate::ThreadActivity>,
    },
    AgentChanged,
    ItemStarted {
        turn: TurnId,
        item: ItemId,
        place: u64,
        kind: ItemKind,
        detail: ItemDetail,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Attached::is_empty")]
        attached: Attached,
    },
    ContentDelta {
        item: ItemId,
        delta: String,
    },
    ItemUpdated {
        item: ItemId,
        detail: ItemDetail,
        #[serde(default, skip_serializing_if = "Attached::is_empty")]
        attached: Attached,
    },
    ItemCompleted {
        turn: TurnId,
        item: ItemId,
        kind: ItemKind,
        text: String,
        status: ItemStatus,
        duration_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Attached::is_empty")]
        attached: Attached,
    },
    ModelRequestCompleted {
        turn: TurnId,
        usage: Usage,
    },
}
