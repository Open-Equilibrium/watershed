use meta_harness_core::{
    AddedRoutine, Agent, AgentChange, AgentChangeKind, AgentChangeOutcome, ArrivedChoice,
    ArrivedRoutine, Attachment, AttachmentKind, Change, ContentMatch, ContentSearch, Delivery,
    Difference, Direction, Elsewhere, ElsewhereStanding, FileContents, HandoffOption, HostProject,
    HostSettings, HostSettingsPatch, Listing, Mention, MissingRoutines, ModelFallback, Permissions,
    ProjectChoice, ProjectFile, ProjectSettings, ProjectSettingsPatch, ProviderLimits, Retention,
    Schedule, ScheduleKind, ScheduledTask, ScheduledTasks, Secret, SettleAfter, SnoozeDay,
    SnoozePreset, Span, TaskSetup, TaskWorkspace, UnfinishedMove, UsageAccessRequest, UsageLimits,
    UsageSource, UsageSummary, WebhookRequest, WebhookSettings, WebhookSignature, WorkflowChoice,
    WorkflowDefinitions, WorkflowFile, WorkflowInbox, WorkflowQuestion, WorkflowRunDetail,
    WritingStylePatch,
};

use super::visible::Visible;
use super::{Mirror, fitting, from_mirror, mirrors, same_kinds};
use crate::api::agents::{
    BridgeAddedRoutine, BridgeAgent, BridgeAgentChange, BridgeAgentChangeKind,
    BridgeAgentChangeOutcome, BridgeArrivedChoice, BridgeArrivedRoutine, BridgeElsewhere,
    BridgeElsewhereStanding, BridgeMention,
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
    BridgeHostSettings, BridgeHostSettingsPatch, BridgeRetention, BridgeSnoozeKind,
    BridgeSnoozePreset,
};
use crate::api::project_settings::{
    BridgeProjectFile, BridgeProjectSettings, BridgeProjectSettingsPatch,
};
use crate::api::scheduled_tasks::{
    BridgeMissingRoutines, BridgeScheduledTask, BridgeScheduledTasks, BridgeTaskSetup,
    BridgeTaskWorkspace, BridgeWebhookHeader, BridgeWebhookRequest, BridgeWebhookSettings,
    BridgeWebhookSignature,
};
use crate::api::session::{BridgeModelFallback, BridgePermissions};
use crate::api::usage::{
    BridgeProviderLimits, BridgeUsageAccessRequest, BridgeUsageSource, BridgeUsageSummary,
};
use crate::api::workflows::{
    BridgeWorkflowChoice, BridgeWorkflowDefinitions, BridgeWorkflowDetail, BridgeWorkflowFile,
    BridgeWorkflowInbox, BridgeWorkflowQuestion,
};
use crate::convert;
use crate::given::each;

same_kinds! {
    BridgePermissions = Permissions { Supervised, AutoAcceptEdits, Auto, FullAccess }
    BridgeAgentChangeKind = AgentChangeKind {
        Name, Instructions, RoutineAdded, RoutineRemoved, RoutineChanged,
    }
    BridgeAgentChangeOutcome = AgentChangeOutcome { Dismissed, Discarded }
    BridgeElsewhereStanding = ElsewhereStanding { Silent, Unlinked, Unclear, Forgotten, Arrived }
    BridgeAttachmentKind = AttachmentKind { Image, File }
    BridgeDirection = Direction { Add, Replace, Remove }
    BridgeScheduleKind = ScheduleKind { Interval, FixedTime, Once, Webhook }
    BridgeDelivery = Delivery { Queue, SteerOrStart }
}

from_mirror! {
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
        elsewhere,
    }
    (elsewhere: Elsewhere) -> BridgeElsewhere { host: elsewhere.host.name(), job, standing }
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
        outcome,
        held,
        outside_liquid,
        shown_in,
        applies,
        created_ms,
    }
    (list: ScheduledTasks) -> BridgeScheduledTasks { tasks, may_miss }
    (missing: MissingRoutines) -> BridgeMissingRoutines {
        agent,
        title: missing.title.name(),
        unfinished,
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
    (settings: WebhookSettings) -> BridgeWebhookSettings { signature, filters }
    (signature: WebhookSignature) -> BridgeWebhookSignature {
        header: signature.header.name(),
        encoding,
        prefix: signature.prefix.name(),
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
    (arrived: ArrivedRoutine) -> BridgeArrivedRoutine {
        routine: convert::automation(arrived.routine),
        prompt: arrived.prompt.lines(),
        model: arrived.model.as_ref().map(convert::model_choice),
        permissions,
        came,
        starts,
        proposed,
        version,
    }
    (choice: BridgeArrivedChoice) -> ArrivedChoice { id, created_at, version }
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
        actions: settings.scripts, auto_pull, file,
    }
    (file: ProjectFile) -> BridgeProjectFile { status, actions: file.scripts }
    (patch: BridgeProjectSettingsPatch) -> ProjectSettingsPatch {
        scripts: patch.actions, auto_pull,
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
        writing_mode: settings.writing.mode,
        custom_instructions: settings.writing.custom_instructions,
        follow_templates: settings.writing.follow_templates,
        snooze_presets, auto_resume_limited_threads, snooze_limited_threads,
        add_project_base_directory, ghq_clone_layout, thread_title_instructions,
        worktrees_directory, worktree_submodules, branch_naming_mode, branch_name_prefix,
        branch_name_instructions, worktree_keep_when, worktree_after, worktree_settled_after,
        worktree_on_delete, worktree_on_merge, worktree_unchanged, worktree_policy_overrides,
        workflows, auto_update_providers, merge_method, remove_agent_credits,
        git_fetch_seconds, continue_after_restarts, keep_awake, suggest_prompts, review_guides,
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
            mode: patch.writing_mode,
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
        keep_awake, suggest_prompts, review_guides,
    }
    (summary: UsageSummary) -> BridgeUsageSummary {
        read_at_ms, buckets, sources, pricing_source: summary.pricing_source.name(), priced_at_ms,
        chatgpt_sharing, access_requests, access_problem: summary.access_problem.text(),
    }
    (request: UsageAccessRequest) -> BridgeUsageAccessRequest {
        instance, driver: request.driver.name(), name: request.name.name(),
    }
    (source: UsageSource) -> BridgeUsageSource {
        host_id, provider: source.provider.name(), shown_path: source.home_path.clone().name(),
        home_path, volume_id, physical_source_id, status, malformed_records, distinct_sessions,
        message: source.message.name(), refreshing,
    }
    (limits: ProviderLimits) -> BridgeProviderLimits {
        provider: limits.provider.name(), limits, account: Some(limits.account.mirror()), source,
    }
    (inbox: WorkflowInbox) -> BridgeWorkflowInbox { runs, questions }
    (detail: WorkflowRunDetail) -> BridgeWorkflowDetail {
        run, steps, questions, resumes_at: detail.resumes_at.name(), retired,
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
            day,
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
                day: self.day,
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
