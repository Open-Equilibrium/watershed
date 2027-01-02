use liquid_core::shared_types::*;
use meta_harness_core::shared_types::*;

use super::as_is;

as_is! {
    AccountCandidate, AccountOverride, AccountProject, AccountRuleKind, AgentChangeKind,
    AgentChangeOutcome, ArrivedChoice, ArtifactPage, AttachmentKind, BackgroundKind, BackgroundTask,
    BranchCommit, BranchCommits, BranchNamingMode, BranchPullRequest, BrokenAccount, CategoryCost,
    ChangeDirection, ChatEventKind, ChatEventState, ChecksState, CompactFirst, ContentMatch,
    ContentSearch, ContextWindow, DefaultMergeMethod, Delivery, EarlierTurns, ElsewhereStanding,
    ExternalUsage, FileAsset, FileChange, FileContents, FileEntry, FileListing, FileOperation,
    FileShell, FilterTest, ForceStop, ForceStopEnd, GitAction, GitHubAccountHost, GitHubRepository,
    GitHubRepositoryLookup, HandoffOption, HandoffProject, HandoffRequest, HostProject,
    HostResources, InstallPhase, InstructionOrigin, IssueComment, IssueEdit, IssueEvent,
    IssueLinkedPullRequest, IssueRef, IssueScope, IssueSummary, IssueThread, IssueTracker, ItemKind,
    KeepWhen, LimitSource, LimitSourceKind, LimitsAccount, LineCount, Lineage, LineageGroup,
    LineageRelation, LineageRow, LinkedIssue, LinkedPullRequest, LinkedThreadProblem, LocalServer,
    MatchSpan, McpSignIn, MediaSize, MissingRoutines, ModelLabel, Pace, PastedBack, Placement,
    PressureKind, PressureWarning, ProjectFileStatus, ProjectScript, ProjectScriptConfig,
    PromptSuggestion, ProviderInstall, ProviderLabel, ProviderProblem, ProviderStatus,
    ProviderStatusKey, ProviderUpdate, PullRequestAbilities, PullRequestActivity,
    PullRequestArtifact, PullRequestArtifacts, PullRequestAt, PullRequestCheck, PullRequestEdit,
    PullRequestKey, PullRequestLabel, PullRequestStack, PullRequestState, PullRequestSummary,
    Reaction, ReadProblem, RemoteOpenTarget, Repository, ResetCreditOption, ResetCreditUse,
    ResetCredits, ResolvedPullRequest, Revertible, ReviewVerdict, RunPhase, SavedLimitSource,
    ScheduleKind, SetupNeed, SetupOffer, SetupPhase, SetupScript, SetupStage, SetupStageKind,
    SetupStatus, SignInMethod, SignInPhase, Signals, SnoozeDay, StackLayer, SubagentAsk,
    SubagentRow, SubagentState, TaskDestination, TaskProject, ThreadComment, ThreadFailure,
    ThreadPullRequest, ThreadState, TimelineEvent, TokenSplit, TokenUsage, ToolAction, ToolApproval,
    TurnStatus, UnfinishedMove, UnusedHome, UpdateState, UsageAccessRequest, UsageBucket,
    UsageLimits, UsagePeriod, UsageRead, UsageWindow, WebhookDelivery, WebhookFilter,
    WebhookSettings, WebhookSignature, WorkflowProblem, WorkflowRunSummary, WorkflowStepEntry,
    WorkflowWrite, WorktreeSetup, WorktreeSubmodules, WritingMode,
}

as_is! {
    AddressKind, Allows, AppAction, AppConnection, AppEntry, AssignedRow,
    CalloutKind, CapabilityFolder, ChartKind, ChartPoint, ChosenPairing, Clipboard,
    ColumnMember, Conversation, ConversationThread, DrawingStyle, DrawnAt, Embed, FieldKind,
    FillLimit, FolderKind, ImportMisfit, LineSetup, LineStyle, LinkKind, LinkedAgentHost,
    LostValue, MarkdownFile, Misfit, MissingPart, NamedAgent, OpenRow, OtherRow, OutsideState,
    Pen, RowTurn, Sensitive, SourceFilter, SourceRepository, SourceTabSetup, SourceUser,
    StaysWhy, TakenOut, Template, TemplateEntry, Tile, ValueMember,
}
