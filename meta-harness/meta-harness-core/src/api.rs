use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::{
    Block, Blocks, Change, Follows, McpServer, ServerTools, SetChoice, Sets, ToolChanges, ValueKind,
};
use crate::diff::{DiffFile, DiffSource};
use crate::files::ContentQuery;
use crate::hosts::{Access, ClientKind};
use crate::{
    GitActionRequest, HostSettingsPatch, ModelChoice, ModelFavorite, Outgoing, Permissions,
    ProjectSettingsPatch, PullRequestQuery, ReviewVerdict, Secret, StartThread, ThreadChange,
    ThreadSummary, UsageAnswer, UsagePeriod, UsagePriceChange, UsageRead,
};

pub const CLIENT_HEADER: &str = "meta-harness-client";

pub const API_HEADER: &str = "meta-harness-api";

pub const PAIRING_HEADER: &str = "meta-harness-pairing";

pub const API_VERSION: u32 = 53;

pub const UNKNOWN_REQUEST: &str = "Meta-Harness does not understand this request";

pub(crate) const PREVIEW_CHUNK: usize = 16 * 1024;
pub(crate) const PREVIEW_WRITE: usize = 4 * PREVIEW_CHUNK;
pub(crate) const PREVIEW_QUEUE: usize = 16;
pub(crate) const DEVICE_WRITE: usize = 64 * 1024;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DeviceCall {
    pub connection: String,
    pub thread: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeviceCallRefusal {
    NotPassed,
    Refused,
    Away,
    Busy,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Pairing {
    pub name: String,
    pub token: Secret,
    pub access: Access,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct T3Pairing {
    pub url: String,
    pub code: Secret,
    pub environment: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Call {
    Host(HostCall),
    Remote(RemoteCall),
    Invite {
        kind: ClientKind,
        access: Access,
    },
    Hosts(HostsCall),
    Project {
        root: String,
        call: ProjectCall,
    },
    Thread {
        root: String,
        id: String,
        call: ThreadCall,
    },
    Git {
        checkout: Checkout,
        call: GitCall,
    },
    Config(ConfigCall),
    Agents(AgentsCall),
    WriteToDeviceLine {
        connection: String,
        data: String,
    },
}

pub(crate) const MAX_MESSAGE_BYTES: usize = 176 * 1024 * 1024;

pub(crate) fn socket_config() -> tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
    tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_MESSAGE_BYTES))
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AgentsCall {
    List,
    Create(crate::agents::NewAgent),
    Remove(String),
    Routines(String),
    AddRoutine {
        name: String,
        routine: crate::agents::NewRoutine,
    },
    RemoveRoutine {
        name: String,
        id: String,
    },
    Update {
        name: String,
        rename: Option<String>,
        icon: Option<String>,
        model: Option<crate::ModelChoice>,
        permissions: Option<crate::Permissions>,
        set: Option<SetChoice>,
    },
    Instructions(String),
    SetInstructions {
        name: String,
        text: String,
    },
    Changes(String),
    Undo {
        name: String,
        change: i64,
    },
    Apply {
        name: String,
        change: i64,
    },
    Mention {
        name: String,
        root: String,
        thread: String,
        text: String,
    },
    Mentions(String),
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HostCall {
    Status,
    Providers,
    EnvironmentName,
    EnvironmentMachine,
    Editors,
    EnvironmentId,
    UnfinishedMoves,
    FinishMove(String),
    TextGenerationModel,
    SetTextGenerationModel(ModelChoice),
    SourceControlWriterModel,
    SetSourceControlWriterModel(Option<ModelChoice>),
    FallbackModel,
    SetFallbackModel(Option<ModelChoice>),
    ModelFallback {
        #[serde(flatten)]
        wanted: ModelChoice,
        #[serde(default)]
        root: Option<String>,
    },
    Favorites,
    SetFavorites(Vec<ModelFavorite>),
    HostSettings,
    UpdateHostSettings(HostSettingsPatch),
    ProjectSettings {
        root: String,
    },
    UpdateProjectSettings {
        root: String,
        patch: ProjectSettingsPatch,
    },
    ProviderStatuses,
    UpdateProvider(String),
    ChangeProvider {
        instance: String,
        change: crate::InstanceChange,
    },
    InstallProvider(String),
    CancelInstall {
        instance: String,
        operation: String,
    },
    StartSignIn {
        instance: String,
        method: Option<String>,
    },
    AcceptSignIn {
        instance: String,
        flow: String,
        step: String,
    },
    FinishSignIn {
        instance: String,
        code: crate::SignInCode,
    },
    CancelSignIn {
        instance: String,
        flow: String,
    },
    SignOut(String),
    ForceStop(String),
    ChangeTask {
        id: String,
        change: crate::TaskChange,
    },
    AddTask(crate::NewTask),
    TaskProjects,
    TaskWebhook(String),
    RenewTaskWebhook(String),
    TaskDeliveries(String),
    TaskRequest {
        id: String,
        delivery: String,
    },
    ToolApprovals,
    RevokeToolApprovals(Vec<crate::ToolApproval>),
    RefreshProvider(String),
    Usage {
        period: UsagePeriod,
        #[serde(default)]
        how: UsageRead,
    },
    UsageLimits {
        fresh: bool,
    },
    UsagePrices,
    SetUsagePrices(Vec<UsagePriceChange>),
    SetUsageAccess {
        instance: String,
        allowed: bool,
        #[serde(default)]
        how: UsageAnswer,
    },
    UseResetCredit {
        instance: String,
        #[serde(default)]
        credit_id: Option<String>,
        #[serde(default)]
        source: Option<String>,
    },
    LimitSources,
    AddLimitSource(crate::NewLimitSource),
    RemoveLimitSource(String),
    Workflows,
    WorkflowRun(String),
    AnswerWorkflow {
        run_id: String,
        name: String,
        choice: String,
        reason: Option<String>,
    },
    ResumeWorkflow(String),
    CancelWorkflow(String),
    WorkflowDefinitions,
    SaveWorkflowDefinition {
        name: String,
        source: String,
    },
    DeleteWorkflowDefinition(String),
    Catalog {
        cwd: String,
        instance: String,
        #[serde(default)]
        set: SetChoice,
        #[serde(default)]
        changes: ToolChanges,
    },
    Projects,
    GitProjects,
    GitHubStatus,
    GitHubAccounts,
    SetGitHubAccount(crate::AccountRule),
    SetGitHubHost {
        host: String,
        on: bool,
    },
    LookupRepository {
        repository: String,
    },
    ThreadsSince(Option<String>),
    SearchThreads {
        query: String,
    },
    CloneProject {
        remote_url: String,
        path: String,
    },
    AddProject {
        root: String,
    },
    UploadAttachment {
        kind: crate::AttachmentKind,
        name: String,
        mime_type: String,
        data: String,
    },
    DiscardAttachment(String),
    StorePastedKey {
        thread: String,
        value: Secret,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RemoteCall {
    On { port: u16 },
    Off,
    Status,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HostsCall {
    T3Pairing {
        label: String,
    },
    Carry {
        thread: String,
        carry: Box<crate::agents::AgentCarry>,
    },
    CarryTools {
        thread: String,
        tools: crate::CarriedTools,
    },
    Adopted {
        thread: String,
        handoff: String,
    },
    FreeDeviceCalls(String),
    HoldsLimits,
    Revoke(String),
    Add {
        address: String,
        code: Secret,
        access: Option<Access>,
    },
    List,
    Remove(String),
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProjectCall {
    Threads,
    Find,
    Start(StartThread),
    Open(String),
    OnlyThreadInWorktree(Box<ThreadSummary>),
    Delete {
        thread: Box<ThreadSummary>,
        worktree: bool,
    },
    DeleteUnused(String),
    Archive {
        thread: String,
        archived: bool,
    },
    Rename {
        thread: String,
        title: String,
    },
    Change {
        thread: String,
        change: ThreadChange,
    },
    MoveThread {
        thread: String,
        root: Option<String>,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ThreadCall {
    Title,
    Worktree,
    Ended,
    Snapshot {
        reach: crate::Reach,
    },
    Earlier(String),
    Requests,
    Turns,
    Statistics,
    Context,
    Model,
    Permissions,
    Record,
    TurnFiles,
    Send {
        text: String,
        steer: bool,
        #[serde(flatten)]
        outgoing: Outgoing,
    },
    Stop,
    Diff {
        from: u64,
        to: u64,
        ignore_whitespace: bool,
    },
    FilePatch {
        from: u64,
        to: u64,
        ignore_whitespace: bool,
        path: String,
    },
    Revert {
        turn: u64,
        restore_files: bool,
    },
    Fork {
        turn: u64,
        #[serde(default)]
        thread: Option<String>,
    },
    SideChat(Option<String>),
    SetPermissions(Permissions),
    SetModel(ModelChoice),
    SetTools {
        set: SetChoice,
        changes: ToolChanges,
        #[serde(default)]
        turned: BTreeMap<String, bool>,
    },
    SendQueuedNow(u64),
    EditQueued {
        turn: u64,
        text: String,
    },
    CancelQueued(u64),
    Respond {
        request: String,
        decision: String,
    },
    Answer {
        request: String,
        answers: Vec<(String, Vec<String>)>,
    },
    Dismiss(String),
    AnswerSecret {
        request: String,
        values: Vec<(String, Secret)>,
    },
    DeclineSecret(String),
    StartMcpSignIn(String),
    FinishMcpSignIn {
        server: String,
        provider_thread: String,
        address: Secret,
    },
    SetBranch {
        branch: String,
        worktree: Option<String>,
    },
    LinkedThreadEarlier {
        environment: String,
        thread: String,
    },
    LinkedCommandOutput {
        environment: String,
        thread: String,
        item: crate::event::ItemId,
    },
    StopServer {
        pid: u32,
        port: u16,
    },
    Terminals,
    TerminalOpen {
        terminal: String,
        cols: u16,
        rows: u16,
    },
    TerminalWrite {
        terminal: String,
        data: String,
    },
    TerminalResize {
        terminal: String,
        cols: u16,
        rows: u16,
    },
    TerminalClear(String),
    TerminalClose(String),
    PreviewOpen(u16),
    PreviewWrite {
        connection: String,
        data: String,
    },
    PreviewClose,
    BrowserOpen {
        url: Option<String>,
        viewport: Option<crate::BrowserViewport>,
        #[serde(default)]
        look: crate::BrowserLook,
    },
    BrowserClose(String),
    BrowserAdjust {
        tab: String,
        adjust: crate::BrowserAdjust,
    },
    BrowserResize {
        tab: String,
        viewport: crate::BrowserViewport,
    },
    BrowserInput {
        connection: String,
        message: serde_json::Value,
    },
    BrowserDownload {
        tab: String,
        id: String,
    },
    BrowserUpload {
        tab: String,
        chooser: String,
        files: Vec<crate::BrowserFile>,
    },
    ListFiles(Option<String>),
    ReadFile(String),
    WriteFile {
        path: String,
        contents: String,
    },
    FileShell,
    HtmlRenderPage {
        attachment: String,
        title: String,
    },
    OpenPath {
        path: String,
        editor: String,
        reveal: bool,
    },
    ReadAsset(String),
    ReadAssetPart {
        path: String,
        offset: u64,
        length: u32,
    },
    ReadMedia(crate::Media),
    RecoverFromLimit {
        resume: Option<bool>,
        snooze: Option<bool>,
    },
    SearchFiles(ContentQuery),
    SetAutomationEnabled {
        id: String,
        enabled: bool,
    },
    SetAutomationDelivery {
        id: String,
        delivery: crate::Delivery,
    },
    RunAutomationNow(String),
    Visit,
    RestartSession,
    UsageLimits,
    SourceLimits,
    Editors,
    OpenInEditor(String),
    HostResources,
    Repositories,
    ProjectScripts,
    Lineage,
    MergeBack,
    Disconnect,
    StopSubagent(String),
    HandoffOptions,
    HandoffStart {
        environment_id: String,
        project_id: Option<String>,
        #[serde(default)]
        request: Option<String>,
    },
    HandoffCancel,
    HandoffDecline(String),
    LinkDecline(String),
    HandoffAdopt,
    CancelSetup,
    RetrySetup(u64),
    MoveQueued {
        turn: u64,
        before: Option<u64>,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Checkout {
    Project(String),
    Thread {
        root: String,
        id: String,
    },
    Repository {
        root: String,
        id: String,
        repository: String,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub(crate) enum GitCall {
    Status,
    Refs {
        query: String,
        cursor: u64,
        limit: u64,
    },
    RemoteBranches {
        query: String,
        cursor: u64,
        limit: u64,
    },
    BranchPullRequests,
    SearchEntries {
        query: String,
        limit: u64,
    },
    Switch(String),
    CreateBranch(String),
    Init,
    Pull,
    DiffFiles {
        source: DiffSource,
        ignore_whitespace: bool,
    },
    FilePatch {
        source: DiffSource,
        file: DiffFile,
        ignore_whitespace: bool,
    },
    BranchCommits(Option<String>),
    ResolvePullRequest(String),
    CheckOutPullRequest {
        reference: String,
        worktree: bool,
    },
    Publish {
        provider: String,
        repository: String,
        public: bool,
    },
    PullRequests(PullRequestQuery),
    PullRequest(u64),
    RunPullRequestAction {
        number: u64,
        #[serde(flatten)]
        action: crate::PullRequestAction,
    },
    PullRequestSizes(Vec<crate::PullRequestAt>),
    ForgetPullRequest(u64),
    UpdatePullRequest {
        number: u64,
        edit: crate::PullRequestEdit,
    },
    ReactToPullRequest {
        number: u64,
        subject: Option<String>,
        content: String,
        reacted: bool,
    },
    ReviewerCandidates {
        number: u64,
        query: Option<String>,
    },
    RequestReviewers {
        number: u64,
        reviewers: Vec<(String, String)>,
        requested: bool,
    },
    LabelCandidates(u64),
    SetPullRequestLabels {
        number: u64,
        labels: Vec<String>,
        applied: bool,
    },
    PullRequestStack(u64),
    PullRequestWorktree(String),
    PullRequestFiles {
        number: u64,
        commit: Option<String>,
    },
    PullRequestActivity(u64),
    PullRequestArtifacts(crate::ArtifactPage),
    PullRequestArtifactHtml {
        at: crate::ArtifactPage,
        artifact: u64,
        updated: String,
    },
    SubmitReview {
        number: u64,
        verdict: ReviewVerdict,
        body: String,
        comments: Vec<crate::LineComment>,
        #[serde(default)]
        expected_head_sha: Option<String>,
    },
    PullRequestThreads(u64),
    PullRequestThreadComments {
        number: u64,
        thread: String,
        cursor: String,
    },
    ReplyToThread {
        number: u64,
        thread: String,
        body: String,
    },
    ResolveThread {
        number: u64,
        thread: String,
        resolved: bool,
    },
    UpdateComment {
        number: u64,
        comment: String,
        body: String,
    },
    ReviewGuide(u64),
    GenerateReviewGuide(u64),
    PullRequestViewed(u64),
    SetPullRequestViewed {
        number: u64,
        files: Vec<(String, bool)>,
    },
    CommentOnPullRequest {
        number: u64,
        body: String,
    },
    Issues(crate::IssueQuery),
    Issue(crate::IssueRef),
    IssueComments {
        reference: crate::IssueRef,
        cursor: String,
    },
    CommentOnIssue {
        reference: crate::IssueRef,
        body: String,
        audience: Option<String>,
    },
    ReactToIssue {
        reference: crate::IssueRef,
        subject: Option<String>,
        content: String,
        reacted: bool,
    },
    IssueThreads(crate::IssueRef),
    UpdateIssue {
        reference: crate::IssueRef,
        edit: crate::IssueEdit,
    },
    SetIssueState {
        reference: crate::IssueRef,
        state: String,
    },
    IssueCandidates {
        scope: crate::IssueScope,
        query: Option<String>,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ConfigCall {
    Current,
    Propose {
        summary: String,
        changes: Vec<Change>,
    },
    Revert(u64),
    Pending,
    Approve(u64),
    Reject(u64),
    Log,
    SetValue {
        server: String,
        kind: ValueKind,
        key: String,
        value: Secret,
    },
    Follows,
    Follow(Follows),
    Apply {
        workspace: Follows,
        blocks: Blocks,
        sets: Option<Box<Sets>>,
        overwrite: Vec<Block>,
        leave: Vec<Block>,
    },
    Compare {
        workspace: String,
        blocks: Blocks,
    },
    Check {
        file: String,
        text: String,
        mcp_server: bool,
    },
    Sets,
    Versions,
    SetVersionCheck(bool),
    FixVersion(McpServer),
    SetThreads,
    ToolChoice {
        server: String,
        thread: String,
    },
    SawTools {
        server: String,
        given: String,
        tools: ServerTools,
    },
    LookUpTools(String),
    ServerTools,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Stream {
    Subscribe {
        root: String,
        id: String,
        reach: crate::Reach,
    },
    Resume {
        root: String,
        id: String,
        since: crate::StreamPoint,
        reach: crate::Reach,
    },
    AgentAnnouncements,
    ThreadChanges,
    HostNotices,
    DeviceCalls,
    TakeDeviceCall(String),
    CallDevice(String),
    ProviderSetup(String),
    ScheduledTasks,
    Servers {
        root: String,
        id: String,
    },
    Automations {
        root: String,
        id: String,
    },
    LineageChanges {
        root: String,
        id: String,
    },
    GitWatch(Checkout),
    GitRun {
        checkout: Checkout,
        request: GitActionRequest,
    },
    Terminal {
        root: String,
        id: String,
        terminal: String,
        cols: u16,
        rows: u16,
    },
    CommandOutput {
        root: String,
        id: String,
        item: crate::event::ItemId,
    },
    LinkedThread {
        root: String,
        id: String,
        environment: String,
        thread: String,
        #[serde(default)]
        through: Option<String>,
    },
    Preview {
        root: String,
        id: String,
        connection: String,
        port: u16,
    },
    BrowserTabs {
        root: String,
        id: String,
    },
    BrowserView {
        root: String,
        id: String,
        connection: String,
        tab: String,
        width: u16,
        height: u16,
    },
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(untagged)]
pub(crate) enum Request {
    Call {
        id: u64,
        call: Box<Call>,
    },
    Stream {
        id: u64,
        stream: Stream,
    },
    Cancel {
        cancel: u64,
        #[serde(default)]
        behind: bool,
    },
    Credit {
        credit: u64,
    },
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(untagged)]
pub(crate) enum Reply {
    Ok { id: u64, ok: serde_json::Value },
    Error { id: u64, error: String },
    Item { id: u64, item: serde_json::Value },
    End { id: u64, end: () },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub t3_version: String,
    pub pid: u32,
    pub revision: u64,
    pub reconciled: bool,
    #[serde(default)]
    pub liq: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct RemoteStatus {
    pub port: u16,
    pub addresses: Vec<String>,
    pub waiting: Option<String>,
}
