use meta_harness_core::{
    AddedRoutine, Agent, AgentChange, AgentChangeKind, Attachment, AttachmentKind,
    BranchNamingMode, CategoryCost, Change, ContentMatch, ContentSearch, DefaultMergeMethod,
    Delivery, Difference, Direction, ExternalUsage, FileContents, FilterTest, HandoffOption,
    HostProject, HostSettings, HostSettingsPatch, KeepWhen, LimitSource, LimitSourceKind,
    LimitsAccount, Listing, Mention, ModelAlias, ModelFallback, ModelPrice, Permissions,
    ProjectChoice, ProjectFile, ProjectFileStatus, ProjectScriptConfig, ProjectSettings,
    ProjectSettingsPatch, ProviderLimits, ResetCreditOption, ResetCreditUse, ResetCredits,
    Retention, SavedLimitSource, Schedule, ScheduleKind, ScheduledTask, Secret, SettleAfter,
    SnoozeDay, SnoozePreset, Span, TaskDestination, TaskProject, TaskSetup, TaskWorkspace,
    TokenSplit, UnfinishedMove, UsageAccessRequest, UsageBucket, UsageLimits, UsagePeriod,
    UsagePrices, UsageRead, UsageSource, UsageSummary, WebhookDelivery, WebhookFilter,
    WebhookRequest, WebhookSettings, WebhookSignature, WorkflowChoice, WorkflowDefinitions,
    WorkflowFile, WorkflowInbox, WorkflowProblem, WorkflowQuestion, WorkflowRunDetail,
    WorkflowRunSummary, WorkflowStepEntry, WorkflowWrite, WorktreeSubmodules, WritingMode,
    WritingStylePatch,
};

use super::visible::Visible;
use super::{Mirror, fitting, from_mirror, mirrors, same_fields, same_kinds};
use crate::api::agents::{
    BridgeAddedRoutine, BridgeAgent, BridgeAgentChange, BridgeAgentChangeKind, BridgeMention,
};
use crate::api::attachments::{BridgeAttachment, BridgeAttachmentKind};
use crate::api::details::{BridgeDelivery, BridgeSchedule, BridgeScheduleKind, BridgeUsageLimits};
use crate::api::files::{
    BridgeContentMatch, BridgeContentSearch, BridgeFileContents, BridgeFileListing, BridgeTextSpan,
};
use crate::api::handoff::{
    BridgeConfigChange, BridgeConfigKind, BridgeDirection, BridgeHandoffOption, BridgeHostProject,
    BridgeProjectChoice, BridgeUnfinishedMove,
};
use crate::api::host_settings::{
    BridgeBranchNamingMode, BridgeDefaultMergeMethod, BridgeHostSettings, BridgeHostSettingsPatch,
    BridgeKeepWhen, BridgeRetention, BridgeSnoozeDay, BridgeSnoozeKind, BridgeSnoozePreset,
    BridgeWorktreeSubmodules, BridgeWritingMode,
};
use crate::api::project_settings::{
    BridgeProjectAction, BridgeProjectFile, BridgeProjectFileStatus, BridgeProjectSettings,
    BridgeProjectSettingsPatch,
};
use crate::api::scheduled_tasks::{
    BridgeFilterTest, BridgeScheduledTask, BridgeTaskDestination, BridgeTaskProject,
    BridgeTaskSetup, BridgeTaskWorkspace, BridgeWebhookDelivery, BridgeWebhookFilter,
    BridgeWebhookHeader, BridgeWebhookRequest, BridgeWebhookSettings, BridgeWebhookSignature,
};
use crate::api::session::{BridgeModelFallback, BridgePermissions};
use crate::api::usage::{
    BridgeCategoryCost, BridgeExternalUsage, BridgeLimitSource, BridgeLimitSourceKind,
    BridgeLimitsAccount, BridgeModelAlias, BridgeModelPrice, BridgeProviderLimits,
    BridgeResetCreditOption, BridgeResetCreditUse, BridgeResetCredits, BridgeSavedLimitSource,
    BridgeTokenSplit, BridgeUsageAccessRequest, BridgeUsageBucket, BridgeUsagePeriod,
    BridgeUsagePrices, BridgeUsageRead, BridgeUsageSource, BridgeUsageSummary,
};
use crate::api::workflows::{
    BridgeWorkflowChoice, BridgeWorkflowDefinitions, BridgeWorkflowDetail, BridgeWorkflowFile,
    BridgeWorkflowInbox, BridgeWorkflowProblem, BridgeWorkflowQuestion, BridgeWorkflowRun,
    BridgeWorkflowStep, BridgeWorkflowWrite,
};
use crate::convert;
use crate::given::each;

same_kinds! {
    BridgePermissions = Permissions { Supervised, AutoAcceptEdits, Auto, FullAccess }
    BridgeAgentChangeKind = AgentChangeKind {
        Name, Instructions, RoutineAdded, RoutineRemoved, RoutineChanged,
    }
    BridgeAttachmentKind = AttachmentKind { Image, File }
    BridgeLimitSourceKind = LimitSourceKind { CliProxy, Http }
    BridgeDirection = Direction { Add, Replace, Remove }
    BridgeWorktreeSubmodules = WorktreeSubmodules { Inherit, Recursive, TopLevel, Skip }
    BridgeBranchNamingMode = BranchNamingMode { Static, Semantic, Custom }
    BridgeDefaultMergeMethod = DefaultMergeMethod { LastSelected, Merge, Squash, Rebase }
    BridgeKeepWhen = KeepWhen { AnyLocalFiles, UncommittedChanges, TrackedChanges }
    BridgeSnoozeDay = SnoozeDay {
        Today, Tomorrow, Monday, Tuesday, Wednesday, Thursday, Friday, Saturday, Sunday,
    }
    BridgeWritingMode = WritingMode { RepoConventions, ConventionalCommits, Custom }
    BridgeProjectFileStatus = ProjectFileStatus { Missing, Invalid, Valid }
    BridgeScheduleKind = ScheduleKind { Interval, FixedTime, Once, Webhook }
    BridgeDelivery = Delivery { Queue, SteerOrStart }
    BridgeTaskDestination = TaskDestination { NewThread, Continue, FreshSession }
    BridgeFilterTest = FilterTest { Equals, NotEquals, In, StartsWith, Exists }
    BridgeUsageRead = UsageRead { Provisional, Complete, Refresh }
}

same_fields! {
    BridgeUsagePeriod = UsagePeriod {
        since_day, until_day, time_zone, since_time, until_time,
    }
    BridgeModelPrice = ModelPrice { model, input, output, cache_read, cache_write }
    BridgeModelAlias = ModelAlias { model, counted_as }
    BridgeProjectAction = ProjectScriptConfig {
        id, name, command, icon, run_on_worktree_create, wait_for_setup, run_on_settle,
        stop_on_settle, preview_url, auto_open_preview,
    }
}

from_mirror! {
    BridgeModelPrice => ModelPrice,
    BridgeModelAlias => ModelAlias,
    BridgeAttachmentKind => AttachmentKind,
    BridgeAttachment => Attachment,
    Attachment => BridgeAttachment,
    HostSettings => BridgeHostSettings,
    BridgeHostSettingsPatch => HostSettingsPatch,
    Listing => BridgeFileListing,
    FileContents => BridgeFileContents,
    ContentSearch => BridgeContentSearch,
}

mirrors! {
    (agent: Agent) -> BridgeAgent {
        id,
        name: agent.name.name(),
        title: agent.title.name(),
        icon,
        named,
        root,
        model: convert::model_choice(&agent.model),
        permissions,
        memory: agent.memory.display().to_string(),
        thread,
        threads,
        next_run_ms: fitting(agent.next_run_ms),
        set_id: agent.set,
    }
    (change: AgentChange) -> BridgeAgentChange {
        id,
        thread,
        turn: fitting(change.turn),
        kind,
        before: change.before.text(),
        after: change.after.text(),
        routine: change
            .routine
            .map(convert::automation),
        undone,
        held,
    }
    (task: ScheduledTask) -> BridgeScheduledTask {
        automation: convert::automation(task.automation),
        prompt: task.prompt.text(),
        thread,
        failure: task.failure.text(),
        setup,
        webhook,
    }
    (setup: TaskSetup) -> BridgeTaskSetup {
        project,
        destination,
        workspace,
        model: convert::model_choice(&setup.model),
        permissions,
    }
    (project: TaskProject) -> BridgeTaskProject {
        id, root, title: project.title.name(), switched_off,
    }
    (settings: WebhookSettings) -> BridgeWebhookSettings { signature, filters }
    (signature: WebhookSignature) -> BridgeWebhookSignature {
        header: signature.header.name(),
        encoding,
        prefix: signature.prefix.name(),
    }
    (filter: WebhookFilter) -> BridgeWebhookFilter {
        path: filter.path.name(),
        test,
        values: filter.values.into_iter().map(Visible::name).collect(),
    }
    (delivery: WebhookDelivery) -> BridgeWebhookDelivery {
        id,
        received_ms: fitting(delivery.received_ms),
        method: delivery.method.name(),
        outcome: delivery.outcome.name(),
        signature_verified,
        pending,
        missing: delivery.missing.into_iter().map(Visible::name).collect(),
        error: delivery.error.text(),
    }
    (request: WebhookRequest) -> BridgeWebhookRequest {
        delivery,
        query: request.query.name(),
        headers: request
            .headers
            .into_iter()
            .map(|(name, value)| BridgeWebhookHeader { name: name.name(), value: value.name() })
            .collect(),
        body: request.body.text(),
        truncated,
        prompt: request.prompt.text(),
    }
    (mention: Mention) -> BridgeMention {
        agent,
        name: mention.name.name(),
        title: mention.title.name(),
        icon,
        thread,
        message,
        text: mention.text.text(),
        created_ms,
        answered,
        answer: mention.answer.text(),
    }
    (added: AddedRoutine) -> BridgeAddedRoutine { id, webhook }
    (attachment: Attachment) -> BridgeAttachment {
        kind, id, shown: attachment.name.clone().name(), name, mime_type, size_bytes,
    }
    (attachment: BridgeAttachment) -> Attachment {
        kind, id, name, mime_type,
        size_bytes: u64::try_from(attachment.size_bytes).unwrap_or_default(),
    }
    (listing: Listing) -> BridgeFileListing { entries, truncated }
    (file: FileContents) -> BridgeFileContents { path, text, truncated, read_only }
    (search: ContentSearch) -> BridgeContentSearch { matches, truncated, regex_error }
    (found: ContentMatch) -> BridgeContentMatch { path, line, text, spans }
    (span: Span) -> BridgeTextSpan { start, end }
    (project: HostProject) -> BridgeHostProject { root, title, remote_url }
    (choice: ProjectChoice) -> BridgeProjectChoice { id, title, workspace_root }
    (option: HandoffOption) -> BridgeHandoffOption {
        environment_id, label, project_id, reason, project_selection_required, project_choices,
    }
    (moved: UnfinishedMove) -> BridgeUnfinishedMove {
        thread, environment, label, arrived_as, limited, trying,
        agent: moved.agent.name(),
        reason: moved.reason.text(),
    }
    (settings: ProjectSettings) -> BridgeProjectSettings {
        actions: settings.scripts.mirror(), auto_pull, file,
    }
    (file: ProjectFile) -> BridgeProjectFile { status, actions: file.scripts.mirror() }
    (patch: BridgeProjectSettingsPatch) -> ProjectSettingsPatch {
        scripts: patch.actions.mirror(), auto_pull,
    }
    (fallback: ModelFallback) -> BridgeModelFallback {
        choice: convert::model_choice(&fallback.choice),
        provider: fallback.provider.name(),
        resets_ms: fitting(fallback.resets_ms),
    }
    (settings: HostSettings) -> BridgeHostSettings {
        settle_on_merge,
        settle_after_days: match settings.settle_after {
            SettleAfter::Off => None,
            SettleAfter::Days(days) => Some(days),
        },
        keep_pull_requests,
        start_from_remote,
        writing_mode: settings.writing.mode.mirror(),
        custom_instructions: settings.writing.custom_instructions,
        follow_templates: settings.writing.follow_templates,
        snooze_presets, auto_resume_limited_threads, snooze_limited_threads,
        add_project_base_directory, ghq_clone_layout, thread_title_instructions,
        worktrees_directory, worktree_submodules, branch_naming_mode, branch_name_prefix,
        branch_name_instructions, worktree_keep_when, worktree_after, worktree_settled_after,
        worktree_on_delete, worktree_on_merge, worktree_unchanged, worktree_policy_overrides,
        workflows, auto_update_providers, merge_method, remove_agent_credits,
        git_fetch_seconds, continue_after_restarts, keep_awake, suggest_prompts,
    }
    (patch: BridgeHostSettingsPatch) -> HostSettingsPatch {
        settle_on_merge,
        settle_after: if patch.settle_after_off {
            Some(SettleAfter::Off)
        } else {
            patch.settle_after_days.map(SettleAfter::Days)
        },
        keep_pull_requests,
        start_from_remote,
        writing: WritingStylePatch {
            mode: patch.writing_mode.mirror(),
            custom_instructions: patch.custom_instructions,
            follow_templates: patch.follow_templates,
        },
        snooze_presets, auto_resume_limited_threads, snooze_limited_threads,
        add_project_base_directory, ghq_clone_layout, thread_title_instructions,
        worktrees_directory, worktree_submodules, branch_naming_mode, branch_name_prefix,
        branch_name_instructions, worktree_keep_when, worktree_after, worktree_settled_after,
        worktree_on_delete, worktree_on_merge, worktree_unchanged, workflows,
        auto_update_providers,
        merge_method, remove_agent_credits, git_fetch_seconds, continue_after_restarts,
        keep_awake, suggest_prompts,
    }
    (summary: UsageSummary) -> BridgeUsageSummary {
        read_at_ms, buckets, sources, pricing_source: summary.pricing_source.name(), priced_at_ms,
        chatgpt_sharing, access_requests, access_problem: summary.access_problem.text(),
    }
    (request: UsageAccessRequest) -> BridgeUsageAccessRequest {
        instance, driver: request.driver.name(), name: request.name.name(),
    }
    (bucket: UsageBucket) -> BridgeUsageBucket {
        day, hour_start, provider: bucket.provider.name(), model: bucket.model.name(),
        source_path, split, reasoning, cost_usd, cache_savings_usd, category_cost, fast_cost_usd,
        ultrafast_cost_usd, speed_premium_usd, records, unpriced_records, unpriced_tokens,
    }
    (split: TokenSplit) -> BridgeTokenSplit { uncached, cached, cache_creation, output }
    (cost: CategoryCost) -> BridgeCategoryCost { input, cache_read, cache_write, output }
    (source: UsageSource) -> BridgeUsageSource {
        host_id, provider: source.provider.name(), shown_path: source.home_path.clone().name(),
        home_path, volume_id, physical_source_id, status, malformed_records, distinct_sessions,
        message: source.message.name(), refreshing,
    }
    (prices: UsagePrices) -> BridgeUsagePrices { models, aliases }
    (used: ResetCreditUse) -> BridgeResetCreditUse { outcome, warning: used.warning.text() }
    (limits: ProviderLimits) -> BridgeProviderLimits {
        provider: limits.provider.name(), limits, account: Some(limits.account.mirror()), source,
    }
    (source: LimitSource) -> BridgeLimitSource {
        id, kind, label: source.label.name(), origin, endpoint, failed, account, instance,
        models,
    }
    (source: SavedLimitSource) -> BridgeSavedLimitSource {
        id, kind, label: source.label.name(), url: source.url.text(), enabled,
    }
    (account: LimitsAccount) -> BridgeLimitsAccount {
        instance, driver: account.driver.name(), name: account.name.name(),
        email: account.email.name(), plan: account.plan.name(), workspace_id, accent_color,
        credential_fingerprint, endpoint, checked_at_ms, quiet, zero_spend_cap, external, reset_credits,
    }
    (usage: ExternalUsage) -> BridgeExternalUsage {
        label: usage.label.name(), url, message: usage.message.text(),
    }
    (credits: ResetCredits) -> BridgeResetCredits {
        available, next_expires_at_ms, next_credit_id, options,
    }
    (option: ResetCreditOption) -> BridgeResetCreditOption {
        credit_id, label: option.label.name(), description: option.description.text(), available,
        expires_at_ms,
    }
    (inbox: WorkflowInbox) -> BridgeWorkflowInbox { runs, questions }
    (detail: WorkflowRunDetail) -> BridgeWorkflowDetail {
        run, steps, questions, resumes_at: detail.resumes_at.name(), retired,
    }
    (run: WorkflowRunSummary) -> BridgeWorkflowRun {
        run_id,
        workflow: run.workflow.name(),
        title: run.title.text(),
        status: run.status.name(),
        detail: run.detail.text(),
        started: run.started.name(),
        updated: run.updated.name(),
        ended: run.ended.name(),
    }
    (step: WorkflowStepEntry) -> BridgeWorkflowStep {
        name: step.name.text(),
        kind: step.kind.name(),
        status: step.status.name(),
        attempts,
        detail: step.detail.text(),
        ahead,
    }
    (question: WorkflowQuestion) -> BridgeWorkflowQuestion {
        run_id, name, title: question.title.text(), choices, asked: question.asked.name(),
    }
    (choice: WorkflowChoice) -> BridgeWorkflowChoice {
        shown: choice.value.clone().name(),
        value,
        description: choice.description.text(),
        require_reason,
    }
    (problem: WorkflowProblem) -> BridgeWorkflowProblem { message: problem.message.text(), line }
    (write: WorkflowWrite) -> BridgeWorkflowWrite { changed, problems }
    (file: WorkflowFile) -> BridgeWorkflowFile {
        shown_name: file.name.clone().name(), name, source, workflows: file.workflows.name(),
        problems,
    }
    (definitions: WorkflowDefinitions) -> BridgeWorkflowDefinitions {
        directory: definitions.directory.name(), single, files, problems,
    }
}

impl Mirror<String> for Secret {
    fn mirror(self) -> String {
        self.to_string()
    }
}

impl Mirror<BridgeTaskWorkspace> for TaskWorkspace {
    fn mirror(self) -> BridgeTaskWorkspace {
        let (base, from_origin, path) = match self {
            Self::Checkout => (None, false, None),
            Self::NewWorktree { base, from_origin } => (Some(base), from_origin, None),
            Self::Worktree { path } => (None, false, Some(path)),
        };
        BridgeTaskWorkspace {
            base,
            from_origin,
            path,
        }
    }
}

impl Mirror<BridgeUsageLimits> for UsageLimits {
    fn mirror(self) -> BridgeUsageLimits {
        convert::usage_limits(self)
    }
}

impl Mirror<BridgeRetention> for Retention {
    fn mirror(self) -> BridgeRetention {
        let (enabled, days) = match self {
            Self::Off => (false, 0),
            Self::Days(days) => (true, days),
        };
        BridgeRetention { enabled, days }
    }
}

impl Mirror<Retention> for BridgeRetention {
    fn mirror(self) -> Retention {
        if self.enabled {
            Retention::Days(self.days)
        } else {
            Retention::Off
        }
    }
}

impl Mirror<BridgeSnoozePreset> for SnoozePreset {
    fn mirror(self) -> BridgeSnoozePreset {
        let (kind, minutes, day, time) = match self {
            Self::After { minutes } => (
                BridgeSnoozeKind::After,
                minutes,
                SnoozeDay::Today,
                String::new(),
            ),
            Self::At { day, time } => (BridgeSnoozeKind::At, 0, day, time),
        };
        BridgeSnoozePreset {
            kind,
            minutes,
            day: day.mirror(),
            time,
        }
    }
}

impl Mirror<SnoozePreset> for BridgeSnoozePreset {
    fn mirror(self) -> SnoozePreset {
        match self.kind {
            BridgeSnoozeKind::After => SnoozePreset::After {
                minutes: self.minutes,
            },
            BridgeSnoozeKind::At => SnoozePreset::At {
                day: self.day.mirror(),
                time: self.time,
            },
        }
    }
}

impl Mirror<BridgeConfigChange> for &Difference {
    fn mirror(self) -> BridgeConfigChange {
        let (kind, name) = match &self.change {
            Change::Instruction { name, .. } => (BridgeConfigKind::Instruction, name),
            Change::Skill { name, .. } => (BridgeConfigKind::Skill, name),
            Change::McpServer { name, .. } => (BridgeConfigKind::McpServer, name),
        };
        BridgeConfigChange {
            kind,
            name: name.clone(),
            direction: self.direction.mirror(),
        }
    }
}

impl BridgeSchedule {
    pub(crate) fn to_core(&self) -> Result<Schedule, String> {
        let every = self.every_ms.map(u64::try_from).transpose();
        Ok(Schedule {
            kind: self.kind.mirror(),
            every_ms: every.map_err(|_| "A routine's numbers are never negative.")?,
            time_of_day: self.time_of_day.clone(),
            weekdays: each(&self.weekdays, |day| {
                u8::try_from(*day).map_err(|_| "A weekday is 0 to 6.".to_owned())
            })?,
            run_at: self.run_at.clone(),
        })
    }
}
