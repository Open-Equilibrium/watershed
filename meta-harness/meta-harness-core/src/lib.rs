mod agents;
pub mod api;
mod arrival;
mod asked;
mod attachments;
mod backlog;
mod composer;
mod config;
mod context;
mod context_record;
mod database;
mod device_threads;
mod diff;
mod event;
mod git;
mod handoff;
#[cfg(any(test, feature = "test-harness"))]
#[allow(clippy::unwrap_used)]
pub mod harness;
mod host;
mod host_settings;
mod hosts;
mod instruction_sources;
mod platform;
mod providers;
pub const T3_THREAD: &str = "T3CODE_THREAD_ID";
pub mod release;
pub mod remote;
mod requests;
mod review;
mod routines;
mod service;
mod shown;
mod statistics;
mod store;
mod t3;
mod thread;
mod thread_list;
pub mod thread_placement;
mod thread_reference;
mod thread_sets;
pub mod thread_signals;
pub mod thread_state;
mod unfinished_moves;
mod util;

pub use agents::{
    AddedRoutine, Agent, AgentCarry, AgentChange, AgentChangeKind, AgentChangeOutcome,
    ArrivedChoice, ArrivedRoutine, CarriedChange, CarriedFile, Elsewhere, ElsewhereStanding,
    Mention, NewAgent, NewRoutine, RoutineStanding,
};
pub use api::{DeviceCall, DeviceCallRefusal, RemoteStatus, UpdateStep, UpdateTo};
pub use arrival::AutomationTransferStatus;
pub use asked::{Answer, TOO_SLOW, Unanswered, asked};
pub use attachments::{Attachment, AttachmentKind};
pub use composer::Outgoing;
pub use config::{
    Action, ApplyReport, Block, BlockKind, BlockReport, BlockState, Blocks, CapabilitySet, Change,
    ChangeDirection, Choices, Current, Diagnostic, Difference, Follows, HostSets, LogEntry,
    McpServer, Proposal, Proposed, Sent, SentBlock, ServerVersion, SetChoice, Sets, SkillSource,
    Submission, SyntaxCheck, ToolChanges, UnusedHome, ValueKeys, ValueKind, Versions, diff_blocks,
    fixed_version, review_import,
};
pub use context::ContextWindow;
pub use diff::{DiffFile, DiffFiles, DiffSection, DiffSource, FileChange, FilePatch, TurnDiff};
pub use event::{
    AgentEvent, ApprovalOption, Attached, ChatEvent, ChatEventKind, ChatEventState, FileOperation,
    HandoffRequest, HtmlRender, ItemDetail, ItemId, ItemKind, ItemStatus, McpSignIn, MediaSize,
    PendingRequest, Question, Request, RequestId, Secret, SecretField, SecretRequest, StepStatus,
    TaskStep, TokenUsage, ToolAction, ToolUse, TurnId,
};
pub use git::{
    ArtifactPage, ChecksState, FileViewed, IssueAbilities, IssueCandidates, IssueComment,
    IssueDetail, IssueEdit, IssueEvent, IssueLinkedPullRequest, IssueListing, IssueQuery, IssueRef,
    IssueScope, IssueSummary, IssueThread, IssueTracker, LabelCandidate, LineComment, LinkedIssue,
    LinkedPullRequest, PullRequestAbilities, PullRequestAction, PullRequestActivity,
    PullRequestArtifact, PullRequestArtifacts, PullRequestAt, PullRequestCheck, PullRequestDetail,
    PullRequestDiff, PullRequestEdit, PullRequestFile, PullRequestKey, PullRequestLabel,
    PullRequestListing, PullRequestQuery, PullRequestStack, PullRequestState, PullRequestSummary,
    Reaction, ReadProblem, ReviewPosition, ReviewThread, ReviewVerdict, ReviewerCandidate,
    StackHeads, StackLayer, ThreadComment, ThreadPullRequest, TimelineEvent,
};
pub use git::{
    BranchChanges, BranchCommit, BranchCommits, BranchPullRequest, BranchPullRequests, ChangedFile,
    FileEntry, Git, GitAction, GitActionRequest, GitProgress, GitStatus, LineCount, Ref, Refs,
    RemoteBranch, RemoteBranches, ResolvedPullRequest,
};
pub use git::{GitHubRepository, GitHubRepositoryLookup, GitHubStatus};
pub use git::{
    GuideAttention, GuideExcerpt, GuideFile, GuideNote, GuideRun, GuideStop, ReviewGuide,
    ReviewGuideState,
};
pub use handoff::{Handoff, HandoffOption, HandoffProject};
pub use host::github_accounts::{
    AccountCandidate, AccountOverride, AccountProject, AccountRule, AccountRuleKind, BrokenAccount,
    GitHubAccountHost,
};
pub use host::limit_sources::{LimitSource, LimitSourceKind, NewLimitSource, SavedLimitSource};
pub use host::model_fallback::ModelFallback;
pub use host::notices::{
    ForceStop, ForceStopEnd, HostNotices, HostPressure, MacMemory, PressureAgent, PressureKind,
    PressureWarning,
};
pub use host::project_settings::{
    ProjectFile, ProjectFileStatus, ProjectScriptConfig, ProjectSettings, ProjectSettingsPatch,
};
pub use host::projects::HostProject;
pub use host::provider_instances::{InstanceChange, NewInstance};
pub use host::provider_labels::{ModelLabel, ProviderLabel};
pub use host::provider_setup::{
    InstallPhase, PastedBack, ProviderInstall, ProviderSetup, ProviderSignIn, SetupClient,
    SignInCode, SignInMethod, SignInPhase, SignInStep,
};
pub use host::provider_status::{
    ProviderProblem, ProviderStatus, ProviderStatusKey, SetupNeed, SetupOffer,
};
pub use host::provider_update::{ProviderUpdate, UpdateState};
pub use host::scheduled_tasks::{
    FilterTest, MissingRoutines, NewTask, ScheduledTask, ScheduledTasks, SignatureEdit,
    TASK_CHANGED, TASK_UNAVAILABLE, TaskChange, TaskDestination, TaskEdit, TaskProject, TaskSetup,
    TaskWorkspace, WaitingRoutine, WebhookDelivery, WebhookFilter, WebhookRequest, WebhookSettings,
    WebhookSignature, zoned_task_time,
};
pub use host::tool_approvals::ToolApproval;
pub use host::usage::{
    CategoryCost, ExternalUsage, LimitsAccount, ModelAlias, ModelPrice, ProviderLimits,
    ResetCreditOption, ResetCreditUse, ResetCredits, TokenSplit, UsageAccessRequest, UsageAnswer,
    UsageBucket, UsagePeriod, UsagePriceChange, UsagePrices, UsageRead, UsageSource, UsageSummary,
    current_period, local_time_zone,
};
pub use host::workflows::{
    WorkflowChoice, WorkflowDefinitions, WorkflowFile, WorkflowInbox, WorkflowProblem,
    WorkflowQuestion, WorkflowRunDetail, WorkflowRunSummary, WorkflowStepEntry, WorkflowWrite,
};
pub use host::{
    AcpAgent, Catalog, Host, HostConfig, HostThread, Model, ModelChoice, ModelFavorite,
    ModelOption, ModelOptionChoice, OptionValue, Permissions, Project, Provider, ProviderSkill,
    SlashCommand, StartThread, ThreadAgent, ThreadChange, ThreadMatch, ThreadSummary, Undoable,
    Workspace,
};
pub use host_settings::{
    BranchNamingMode, DefaultMergeMethod, HostSettings, HostSettingsPatch, KeepWhen, Retention,
    SettleAfter, SnoozeDay, SnoozePreset, WorktreeSubmodules, WritingMode, WritingStyle,
    WritingStylePatch,
};
pub use hosts::{Access, ClientInfo, ClientKind, DEFAULT_REMOTE_PORT, HostList, LinkedHostInfo};
pub use instruction_sources::{InstructionOrigin, InstructionSource};
pub use platform::owner_only;
pub use providers::{NAMED_WINDOWS, PROVIDERS, plan_capacity};
pub use remote::{DeviceLine, DeviceReader, DeviceWriter, LineageChanges};
pub use review::ReviewComment;
pub use service::undo::{check_databases, settle, undo};
pub use service::{
    CONNECTION_FILE, Service, ServiceConfig, Trial, UpdateSteps, Updates, default_home,
};
pub use shown::{ShownLines, ShownName, ShownText};
pub use statistics::{ModelUsage, Statistics, ToolCalls, TurnStatistics};
pub use t3::{FIRST_WAIT, Watch, in_time, running_t3, t3_version};
pub(crate) use thread::Thread;
pub use thread::files::{
    ContentMatch, ContentQuery, ContentSearch, FileAsset, FileContents, FileListing, MatchSpan,
    Media,
};
pub use thread::{
    Automation, BackgroundKind, BackgroundTask, BrowserAdjust, BrowserDownload, BrowserFile,
    BrowserLook, BrowserViewItem, BrowserViewport, ChatItem, CommandOutputFrame, CommandOutputKind,
    CompactFirst, Delivery, EarlierItems, EarlierTurns, FileShell, HostResources, LimitPause,
    Lineage, LineageGroup, LineageRelation, LineageRow, LinkedThreadFailure, LinkedThreadFrame,
    LinkedThreadProblem, LinkedThreadView, LocalServer, MAX_BROWSER_FILE_BYTES, MAX_BROWSER_FILES,
    McpSignInPage, Pace, ProjectScript, PromptSuggestion, QueuedMessage, QueuedSource, Reach,
    RemoteOpenTarget, Repository, Resumed, Revertible, RunPhase, RunStatus, Schedule, ScheduleKind,
    ServerBrowserTab, ServerBrowserTabState, SetupPhase, SetupScript, SetupStage, SetupStageKind,
    SetupStatus, Snapshot, StreamPoint, SubagentAsk, SubagentRow, SubagentState, TerminalEvent,
    ThreadActivity, ThreadEvent, ThreadFailure, Turn, TurnFile, TurnStatus, UsageLimits,
    UsageWindow, WorktreeSetup,
};
pub use thread_placement::Placement;
pub use thread_reference::ThreadReference;
pub use thread_sets::{CarriedTools, Ceilings, ThreadSet, ThreadTools};
pub use thread_signals::Signals;
pub use thread_state::ThreadState;
pub use unfinished_moves::UnfinishedMove;
pub use util::{json_size, rfc3339_millis};
pub use visible_text::{from_visible, hides, visible, visible_lines, visible_name};

#[cfg(test)]
mod tests;

pub(crate) fn spawn(
    command: &mut tokio::process::Command,
) -> std::io::Result<tokio::process::Child> {
    spawn_alone(|| command.spawn())
}

pub(crate) fn spawn_alone<T>(spawn: impl FnOnce() -> T) -> T {
    static SPAWNING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _alone = util::lock(&SPAWNING);
    spawn()
}

pub mod shared_types {
    pub use crate::agents::{AgentChangeOutcome, ArrivedChoice, ElsewhereStanding};
    pub use crate::git::{
        ArtifactPage, BranchCommit, BranchCommits, BranchPullRequest, FileEntry, GitAction,
        GitHubRepository, GitHubRepositoryLookup, IssueComment, IssueEdit, IssueEvent,
        IssueLinkedPullRequest, IssueRef, IssueScope, IssueSummary, IssueThread, IssueTracker,
        LineCount, LinkedIssue, LinkedPullRequest, PullRequestAbilities, PullRequestActivity,
        PullRequestArtifact, PullRequestArtifacts, PullRequestAt, PullRequestCheck,
        PullRequestEdit, PullRequestKey, PullRequestLabel, PullRequestStack, PullRequestSummary,
        Reaction, ReadProblem, ResolvedPullRequest, ReviewVerdict, StackLayer, ThreadComment,
        TimelineEvent,
    };
    pub use crate::host::limit_sources::{LimitSource, LimitSourceKind, SavedLimitSource};
    pub use crate::host::notices::{ForceStop, ForceStopEnd, PressureKind, PressureWarning};
    pub use crate::host::project_settings::{ProjectFileStatus, ProjectScriptConfig};
    pub use crate::host::provider_labels::{ModelLabel, ProviderLabel};
    pub use crate::host::provider_setup::{InstallPhase, ProviderInstall};
    pub use crate::host::provider_status::{SetupNeed, SetupOffer};
    pub use crate::host::provider_update::{ProviderUpdate, UpdateState};
    pub use crate::host::scheduled_tasks::{
        FilterTest, TaskDestination, TaskProject, WebhookDelivery, WebhookFilter,
    };
    pub use crate::host::usage::{
        CategoryCost, ExternalUsage, LimitsAccount, ResetCreditOption, ResetCreditUse,
        ResetCredits, TokenSplit, UsageBucket, UsagePeriod, UsageRead,
    };
    pub use crate::host::workflows::{
        WorkflowProblem, WorkflowRunSummary, WorkflowStepEntry, WorkflowWrite,
    };
    pub use crate::host_settings::{
        BranchNamingMode, DefaultMergeMethod, KeepWhen, SnoozeDay, WorktreeSubmodules, WritingMode,
    };
    pub use crate::{
        AccountCandidate, AccountOverride, AccountProject, AccountRuleKind, AgentChangeKind,
        AttachmentKind, BackgroundKind, BackgroundTask, BrokenAccount, ChangeDirection,
        ChatEventKind, ChatEventState, ChecksState, CompactFirst, ContentMatch, ContentSearch,
        ContextWindow, Delivery, EarlierTurns, FileAsset, FileChange, FileContents, FileListing,
        FileOperation, FileShell, GitHubAccountHost, HandoffOption, HandoffProject, HandoffRequest,
        HostProject, HostResources, InstructionOrigin, ItemKind, Lineage, LineageGroup,
        LineageRelation, LineageRow, LinkedThreadProblem, LocalServer, MatchSpan, McpSignIn,
        MediaSize, MissingRoutines, Pace, PastedBack, Placement, ProjectScript, PromptSuggestion,
        ProviderProblem, ProviderStatus, ProviderStatusKey, PullRequestState, RemoteOpenTarget,
        Repository, Revertible, RunPhase, ScheduleKind, SetupPhase, SetupScript, SetupStage,
        SetupStageKind, SetupStatus, SignInMethod, SignInPhase, Signals, SubagentAsk, SubagentRow,
        SubagentState, ThreadFailure, ThreadPullRequest, ThreadState, TokenUsage, ToolAction,
        ToolApproval, TurnStatus, UnfinishedMove, UnusedHome, UsageAccessRequest, UsageLimits,
        UsageWindow, WebhookSettings, WebhookSignature, WorktreeSetup,
    };
}
