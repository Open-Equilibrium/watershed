use meta_harness_core::{
    AgentEvent, Attached, Automation, ChatItem, ChecksState, Context, FileAsset, GitStatus, Group,
    GuideRun, GuideStop, HostResources, ItemDetail, ItemKind, ItemStatus, Lineage, LineageRow,
    LocalServer, ModelChoice, OptionValue, Pace, PendingRequest, Placement, ProjectScript,
    Provider, PullRequestCheck, PullRequestDetail, PullRequestFile, PullRequestState,
    PullRequestSummary, Question, QueuedMessage, QueuedSource, Relation, Repository, Request,
    ReviewGuideState, ReviewThread, RunStatus, ScheduleKind, Signals, Snapshot, Statistics,
    StepStatus, SubagentAsk, SubagentRow, SubagentState, ThreadChange, ThreadComment, ThreadEvent,
    ThreadPullRequest, ThreadState, ThreadSummary, TimelineEvent, Turn, TurnDiff, TurnStatus,
    Undoable, Usage, UsageLimits, visible, visible_lines, visible_name,
};

use crate::api::details::{
    BridgeAutomation, BridgeHostResources, BridgeLineage, BridgeLineageGroup,
    BridgeLineageRelation, BridgeLineageRow, BridgeLocalServer, BridgePace, BridgeProjectScript,
    BridgeRepository, BridgeRunStatus, BridgeSchedule, BridgeScheduleKind, BridgeSubagent,
    BridgeSubagentAsk, BridgeSubagentState, BridgeUsageLimits, BridgeUsageWindow,
};
use crate::api::events::{
    BridgeApproval, BridgeApprovalOption, BridgeChangeStatus, BridgeDiffSection, BridgeEvent,
    BridgeEventKind, BridgeFileChange, BridgeHtmlRender, BridgeItem, BridgeItemKind,
    BridgeMcpSignIn, BridgeOpening, BridgeQuestion, BridgeRenderHeight, BridgeRequest,
    BridgeSecretField, BridgeSecretRequest, BridgeSteer, BridgeStepStatus, BridgeTaskStep,
    BridgeUsage,
};
use crate::api::files::BridgeFileAsset;
use crate::api::git::{
    BridgeArtifactHtml, BridgeBranchPullRequest, BridgeGitStatus, BridgeGuide, BridgeGuideExcerpt,
    BridgeGuideFile, BridgeGuideNote, BridgeGuideRun, BridgeGuideStop, BridgePullRequestCheck,
    BridgePullRequestDetail, BridgePullRequestFile, BridgePullRequestSummary, BridgeReviewGuide,
    BridgeReviewThread, BridgeThreadComment, BridgeTimelineEvent,
};
use crate::api::session::{
    BridgeChecksState, BridgeModel, BridgeModelChoice, BridgeModelOption, BridgeProvider,
    BridgePullRequestState, BridgeThreadChange, BridgeThreadPlacement, BridgeThreadPullRequest,
    BridgeThreadSignals, BridgeThreadState, BridgeThreadSummary, BridgeThreadUndo,
};
use crate::api::thread::{
    BridgeContext, BridgeModelUsage, BridgeQueuedMessage, BridgeQueuedSource, BridgeSnapshot,
    BridgeStatistics, BridgeToolCalls, BridgeTranscriptItem, BridgeTurn, BridgeTurnStatistics,
    BridgeTurnStatus,
};
use crate::mirror::Mirror;

pub(crate) fn int(value: impl TryInto<i64>) -> i64 {
    value.try_into().unwrap_or(i64::MAX)
}

pub(crate) fn event(kind: BridgeEventKind, sequence: i64) -> BridgeEvent {
    BridgeEvent {
        kind,
        sequence,
        turn: None,
        item: None,
        text: None,
        usage: None,
        request: None,
        request_id: None,
        activity: None,
    }
}

fn item_kind(kind: ItemKind) -> BridgeItemKind {
    match kind {
        ItemKind::UserMessage => BridgeItemKind::UserMessage,
        ItemKind::AssistantMessage => BridgeItemKind::AssistantMessage,
        ItemKind::Reasoning => BridgeItemKind::Reasoning,
        ItemKind::CommandExecution => BridgeItemKind::CommandExecution,
        ItemKind::FileChange => BridgeItemKind::FileChange,
        ItemKind::DynamicToolCall => BridgeItemKind::DynamicToolCall,
        ItemKind::Error => BridgeItemKind::Error,
        ItemKind::TaskList => BridgeItemKind::TaskList,
        ItemKind::ProposedPlan => BridgeItemKind::ProposedPlan,
        ItemKind::ApprovalRequest => BridgeItemKind::ApprovalRequest,
        ItemKind::SystemNotice => BridgeItemKind::SystemNotice,
        ItemKind::Event => BridgeItemKind::Event,
    }
}

fn item(
    id: meta_harness_core::ItemId,
    kind: ItemKind,
    detail: &ItemDetail,
    status: Option<ItemStatus>,
    (duration_ms, at_ms): (Option<u64>, Option<u64>),
    attached: Attached,
) -> BridgeItem {
    let (tool, target) = match detail {
        ItemDetail::Tool { name, target, .. } => {
            (Some(visible_name(name)), Some(visible_name(target)))
        }
        ItemDetail::None
        | ItemDetail::Tasks { .. }
        | ItemDetail::Routine { .. }
        | ItemDetail::Opening { .. }
        | ItemDetail::Message { .. }
        | ItemDetail::HtmlRender(_)
        | ItemDetail::Request { .. }
        | ItemDetail::Steer { .. }
        | ItemDetail::Notice { .. }
        | ItemDetail::Event(_)
        | ItemDetail::Sent { .. } => (None, None),
    };
    let routine = match detail {
        ItemDetail::Routine { task } => Some(task.clone()),
        _ => None,
    };
    let opening = match detail {
        ItemDetail::Opening { handoff: false } => BridgeOpening::Start,
        ItemDetail::Opening { handoff: true } => BridgeOpening::Handoff,
        _ => BridgeOpening::None,
    };
    let steps = match detail {
        ItemDetail::Tasks { steps } => steps
            .iter()
            .map(|step| BridgeTaskStep {
                text: visible_name(&step.text),
                status: match step.status {
                    StepStatus::Pending => BridgeStepStatus::Pending,
                    StepStatus::Running => BridgeStepStatus::Running,
                    StepStatus::Completed => BridgeStepStatus::Completed,
                },
            })
            .collect(),
        _ => Vec::new(),
    };
    let render = match detail {
        ItemDetail::HtmlRender(render) => Some(BridgeHtmlRender {
            attachment_id: render.attachment_id.clone(),
            title: visible_name(&render.title),
            height: i64::from(render.height),
            heights: render
                .heights
                .iter()
                .map(|&(width, height)| BridgeRenderHeight {
                    width: i64::from(width),
                    height: i64::from(height),
                })
                .collect(),
        }),
        _ => None,
    };
    let sent = match detail {
        ItemDetail::Sent { text } => Some(text.clone()),
        _ => None,
    };
    BridgeItem {
        id: int(id.0),
        kind: item_kind(kind),
        tool,
        target,
        ended: status.is_some(),
        failed: status == Some(ItemStatus::Failed),
        stopped: matches!(status, Some(ItemStatus::Stopped | ItemStatus::Declined)),
        declined: status == Some(ItemStatus::Declined),
        request_id: match detail {
            ItemDetail::Request { request } => Some(request.0.clone()),
            _ => None,
        },
        message_id: match detail {
            ItemDetail::Message { message_id } => Some(message_id.clone()),
            _ => None,
        },
        warning: matches!(detail, ItemDetail::Notice { warning: true, .. }),
        mcp_sign_in: match detail {
            ItemDetail::Notice {
                sign_in: Some(sign_in),
                ..
            } => Some(BridgeMcpSignIn {
                server: visible_name(&sign_in.server),
                requested: sign_in.requested,
                at_ms: sign_in.at_ms.map(int),
            }),
            _ => None,
        },
        steer: match detail {
            ItemDetail::Steer { waiting, promoted } => Some(BridgeSteer {
                waiting: *waiting,
                promoted: *promoted,
            }),
            _ => None,
        },
        duration_ms: duration_ms.map(int),
        at_ms: at_ms.map(int),
        used: match detail {
            ItemDetail::Tool { used, .. } => used.as_deref().cloned().mirror(),
            _ => None,
        },
        event: match detail {
            ItemDetail::Event(event) => Some(event.as_ref().clone().mirror()),
            _ => None,
        },
        files: attached.files.mirror(),
        sizes: attached.sizes.mirror(),
        fresh_session: attached.fresh_session,
        steps,
        routine,
        opening,
        render,
        sent,
    }
}

fn usage(usage: Usage) -> BridgeUsage {
    BridgeUsage {
        input: int(usage.input),
        output: int(usage.output),
        cache_read: int(usage.cache_read),
        cache_write: int(usage.cache_write),
        reasoning: int(usage.reasoning),
    }
}

pub(crate) fn answer_values(
    questions: &[Question],
    id: &str,
    values: Vec<String>,
    typed: bool,
) -> Vec<String> {
    if typed {
        return values;
    }
    let options = questions
        .iter()
        .find(|q| q.id == id)
        .map_or(&[][..], |q| &q.options[..]);
    values
        .into_iter()
        .map(|value| {
            options
                .iter()
                .find(|(label, _)| visible_name(label) == value)
                .map_or(value, |(label, _)| label.clone())
        })
        .collect()
}

pub(crate) fn request(pending: PendingRequest) -> BridgeRequest {
    let (approval, questions, secret) = match pending.request {
        Request::Approval {
            kind,
            prompt,
            reason,
            options,
        } => (
            Some(BridgeApproval {
                kind,
                prompt: visible(&prompt),
                reason: reason.map(|reason| visible(&reason)),
                options: options
                    .into_iter()
                    .map(|o| BridgeApprovalOption {
                        for_project: o.for_project(),
                        decision: o.decision,
                        label: visible_name(&o.label),
                        warning: o.warning.map(|warning| visible(&warning)),
                    })
                    .collect(),
            }),
            Vec::new(),
            None,
        ),
        Request::Questions(questions) => (
            None,
            questions
                .into_iter()
                .map(|q| BridgeQuestion {
                    id: q.id,
                    header: visible_name(&q.header),
                    question: visible(&q.question),
                    descriptions: q.options.iter().map(|(_, d)| visible(d)).collect(),
                    options: q
                        .options
                        .iter()
                        .map(|(label, _)| visible_name(label))
                        .collect(),
                    multi_select: q.multi_select,
                    custom: q.custom,
                })
                .collect(),
            None,
        ),
        Request::Secret(asked) => (
            None,
            Vec::new(),
            Some(BridgeSecretRequest {
                label: visible_name(&asked.label),
                reason: visible(&asked.reason),
                url: asked.url,
                file: asked.file,
                fields: asked
                    .fields
                    .into_iter()
                    .map(|f| BridgeSecretField {
                        name: f.name,
                        label: visible_name(&f.label),
                        placeholder: f.placeholder.map(|p| visible_name(&p)),
                        secret: f.secret,
                        optional: f.optional,
                    })
                    .collect(),
            }),
        ),
    };
    BridgeRequest {
        id: pending.id.0,
        turn: int(pending.turn.0),
        approval,
        questions,
        secret,
    }
}

impl From<ThreadEvent> for BridgeEvent {
    fn from(event: ThreadEvent) -> Self {
        let sequence = int(event.sequence);
        let with = |kind, turn: Option<u64>| BridgeEvent {
            turn: turn.map(int),
            ..crate::convert::event(kind, sequence)
        };
        match event.event {
            AgentEvent::TurnStarted { turn } => with(BridgeEventKind::TurnStarted, Some(turn.0)),
            AgentEvent::TurnCompleted { turn, .. } => {
                with(BridgeEventKind::TurnCompleted, Some(turn.0))
            }
            AgentEvent::TurnAborted { turn, .. } => {
                with(BridgeEventKind::TurnAborted, Some(turn.0))
            }
            AgentEvent::TurnsChanged => with(BridgeEventKind::TurnsChanged, None),
            AgentEvent::ThreadChanged => with(BridgeEventKind::ThreadChanged, None),
            AgentEvent::ActivityChanged { activity } => BridgeEvent {
                activity: Some((*activity).mirror()),
                ..with(BridgeEventKind::ActivityChanged, None)
            },
            AgentEvent::AgentChanged => with(BridgeEventKind::AgentChanged, None),
            AgentEvent::RolledBack => with(BridgeEventKind::RolledBack, None),
            AgentEvent::RequestOpened { request: pending } => BridgeEvent {
                turn: Some(int(pending.turn.0)),
                request: Some(request(pending)),
                ..with(BridgeEventKind::RequestOpened, None)
            },
            AgentEvent::RequestResolved { request } => BridgeEvent {
                request_id: Some(request.0),
                ..with(BridgeEventKind::RequestResolved, None)
            },
            AgentEvent::ItemStarted {
                turn,
                item: id,
                kind,
                detail,
                at_ms,
                attached,
            } => BridgeEvent {
                item: Some(item(id, kind, &detail, None, (None, at_ms), attached)),
                ..with(BridgeEventKind::ItemStarted, Some(turn.0))
            },
            AgentEvent::ContentDelta { item: id, delta } => BridgeEvent {
                item: Some(item(
                    id,
                    ItemKind::AssistantMessage,
                    &ItemDetail::None,
                    None,
                    (None, None),
                    Attached::default(),
                )),
                text: Some(delta),
                ..with(BridgeEventKind::ContentDelta, None)
            },
            AgentEvent::ItemUpdated {
                item: id,
                detail,
                attached,
            } => BridgeEvent {
                item: Some(item(
                    id,
                    ItemKind::TaskList,
                    &detail,
                    None,
                    (None, None),
                    attached,
                )),
                ..with(BridgeEventKind::ItemUpdated, None)
            },
            AgentEvent::ItemCompleted {
                turn,
                item: id,
                kind,
                text,
                status,
                duration_ms,
                at_ms,
                attached,
            } => BridgeEvent {
                item: Some(item(
                    id,
                    kind,
                    &ItemDetail::None,
                    Some(status),
                    (duration_ms, at_ms),
                    attached,
                )),
                text: Some(text),
                ..with(BridgeEventKind::ItemCompleted, Some(turn.0))
            },
            AgentEvent::ModelRequestCompleted {
                turn, usage: used, ..
            } => BridgeEvent {
                usage: Some(usage(used)),
                ..with(BridgeEventKind::ModelRequestCompleted, Some(turn.0))
            },
        }
    }
}

pub(crate) fn snapshot(snapshot: Snapshot) -> BridgeSnapshot {
    BridgeSnapshot {
        sequence: int(snapshot.sequence),
        turns: snapshot.turns.into_iter().map(turn).collect(),
        transcript: snapshot
            .transcript
            .into_iter()
            .map(transcript_item)
            .collect(),
        requests: snapshot.requests.into_iter().map(request).collect(),
        handoff: snapshot.handoff.map(crate::api::handoff::handoff_of),
        tools: snapshot.tools.mirror(),
        instructions: snapshot.instructions.mirror(),
        activity: snapshot.activity.mirror(),
    }
}

pub(crate) fn transcript_item(chat: ChatItem) -> BridgeTranscriptItem {
    BridgeTranscriptItem {
        item: item(
            chat.id,
            chat.kind,
            &chat.detail,
            chat.status,
            (chat.duration_ms, chat.at_ms),
            chat.attached,
        ),
        turn: int(chat.turn.0),
        text: chat.text,
    }
}

pub(crate) fn turn(turn: Turn) -> BridgeTurn {
    BridgeTurn {
        number: int(turn.number),
        status: match turn.status {
            TurnStatus::Queued => BridgeTurnStatus::Queued,
            TurnStatus::Running => BridgeTurnStatus::Running,
            TurnStatus::Completed => BridgeTurnStatus::Completed,
            TurnStatus::Aborted => BridgeTurnStatus::Aborted,
        },
        prompt: turn.prompt,
        started_ms: turn.started_ms.map(int),
        ended_ms: turn.ended_ms.map(int),
        files: int(turn.files.len()),
        added: int(turn.added),
        removed: int(turn.removed),
        checkpoint: turn.checkpoint,
        repositories_changed: turn.repositories_changed,
        retryable: turn.retryable,
        queued: turn.queued.map(queued),
    }
}

fn queued(message: QueuedMessage) -> BridgeQueuedMessage {
    let mut shown = BridgeQueuedMessage {
        source: BridgeQueuedSource::User,
        routine: None,
        thread: None,
        environment: None,
        title: None,
        files: message.files.mirror(),
        has_context: message.has_context,
    };
    shown.source = match message.source {
        QueuedSource::User => BridgeQueuedSource::User,
        QueuedSource::Routine { task } => {
            shown.routine = Some(task);
            BridgeQueuedSource::Routine
        }
        QueuedSource::Agent {
            thread,
            environment,
            title,
        } => {
            shown.thread = thread;
            shown.environment = environment;
            shown.title = title.as_deref().map(visible_name);
            BridgeQueuedSource::Agent
        }
        QueuedSource::Host => BridgeQueuedSource::Host,
        QueuedSource::Completion => BridgeQueuedSource::Completion,
    };
    shown
}

pub(crate) fn statistics(statistics: Statistics) -> BridgeStatistics {
    let model = |m: meta_harness_core::ModelUsage| BridgeModelUsage {
        model: visible_name(&m.model),
        usage: usage(m.usage),
        responses: int(m.responses),
    };
    BridgeStatistics {
        models: statistics.models.into_iter().map(model).collect(),
        tools: statistics
            .tools
            .into_iter()
            .map(|t| BridgeToolCalls {
                name: visible_name(&t.name),
                succeeded: int(t.succeeded),
                failed: int(t.failed),
                cancelled: int(t.cancelled),
                open: int(t.open),
                duration_ms: t.duration_ms.map(int),
            })
            .collect(),
        turns: statistics
            .turns
            .into_iter()
            .map(|t| BridgeTurnStatistics {
                number: t.entry.parse().unwrap_or_default(),
                prompt: t.prompt,
                started_ms: t.started_ms.map(int),
                ended_ms: t.ended_ms.map(int),
                models: t.models.into_iter().map(model).collect(),
                tool_ms: t.tool_ms.map(int),
                failed: int(t.failed),
            })
            .collect(),
        started_ms: statistics.started_ms.map(int),
        ended_ms: statistics.ended_ms.map(int),
    }
}

pub(crate) fn artifact_html(html: String) -> BridgeArtifactHtml {
    BridgeArtifactHtml {
        source: visible_lines(&html),
        page: html,
    }
}

pub(crate) fn context(context: Context) -> BridgeContext {
    BridgeContext {
        tokens: context.tokens.map(int),
        window: int(context.window),
        compacts_at: context.compacts_at.map(int),
    }
}

pub(crate) fn provider(provider: Provider) -> BridgeProvider {
    BridgeProvider {
        instance: provider.instance,
        driver: provider.driver,
        name: visible_name(&provider.name),
        available: provider.available,
        models: provider
            .models
            .into_iter()
            .map(|m| BridgeModel {
                id: m.id,
                name: visible_name(&m.name),
                short_name: m.short_name.as_deref().map(visible_name),
                sub_provider: m.sub_provider.as_deref().map(visible_name),
                is_new: m.is_new,
                is_legacy: m.is_legacy,
                options: m
                    .options
                    .into_iter()
                    .map(|o| BridgeModelOption {
                        id: o.id,
                        label: visible_name(&o.label),
                        role: o.role,
                        toggle: o.toggle,
                        labels: o.choices.iter().map(|c| visible_name(&c.label)).collect(),
                        descriptions: o
                            .choices
                            .iter()
                            .map(|c| visible(c.description.as_deref().unwrap_or_default()))
                            .collect(),
                        choices: o.choices.into_iter().map(|c| c.id).collect(),
                        default: o.default,
                        current: o.current,
                    })
                    .collect(),
            })
            .collect(),
    }
}

pub(crate) fn model_choice(choice: &ModelChoice) -> BridgeModelChoice {
    let options = &choice.options;
    BridgeModelChoice {
        instance: choice.instance.clone(),
        model: choice.model.clone(),
        option_ids: options.iter().map(|(id, _)| id.clone()).collect(),
        values: options
            .iter()
            .map(|(_, value)| match value {
                OptionValue::Toggle(on) => on.to_string(),
                OptionValue::Text(text) => text.clone(),
            })
            .collect(),
        toggle_ids: options
            .iter()
            .filter(|(_, value)| matches!(value, OptionValue::Toggle(_)))
            .map(|(id, _)| id.clone())
            .collect(),
    }
}

pub(crate) fn to_model_choice(choice: BridgeModelChoice) -> Result<ModelChoice, String> {
    if choice.option_ids.len() != choice.values.len() {
        return Err("The model's options do not match their values.".to_owned());
    }
    let toggles = choice.toggle_ids;
    Ok(ModelChoice {
        instance: choice.instance,
        model: choice.model,
        options: choice
            .option_ids
            .into_iter()
            .zip(choice.values)
            .map(|(id, value)| {
                let value = if toggles.contains(&id) {
                    OptionValue::Toggle(value == "true")
                } else {
                    OptionValue::Text(value)
                };
                (id, value)
            })
            .collect(),
    })
}

pub(crate) fn thread_title(title: String) -> String {
    visible_name(&title)
}

pub(crate) fn thread_title_input(title: String) -> String {
    meta_harness_core::from_visible(&title)
}

pub(crate) fn thread_summary(thread: ThreadSummary) -> BridgeThreadSummary {
    BridgeThreadSummary {
        id: thread.id,
        title: thread_title(thread.title),
        updated_ms: thread.updated_ms.map(int),
        branch: thread.branch,
        worktree: thread.worktree.map(|p| p.to_string_lossy().into_owned()),
        running: thread.running,
        archived: thread.archived,
        visited_ms: thread.visited_ms.map(int),
        state: thread.state.map(thread_state),
        placement: placement(thread.placement),
        regenerating_title: thread.regenerating_title,
        pull_request: thread.pull_request.map(thread_pull_request),
        links: Some(thread.links.mirror()),
        issues: Some(thread.issues.mirror()),
        signals: thread_signals(thread.signals),
        provider: thread.provider,
        model: thread.model.map(|model| visible_name(&model)),
        earlier_providers: thread
            .earlier_providers
            .iter()
            .map(|earlier| visible_name(earlier))
            .collect(),
    }
}

fn thread_signals(signals: Signals) -> BridgeThreadSignals {
    BridgeThreadSignals {
        child: signals.child,
        side_chat_of: signals.side_chat_of,
        provider_subagent: signals.provider_subagent,
        subagents: signals.subagents,
        terminals: signals.terminals,
        request: signals.request,
        run: signals.run,
        failed_run: signals.failed_run,
        finished_ms: signals.finished_ms.map(int),
        quiet: signals.quiet,
        background_wake: signals.background_wake,
        auto_settle_off: signals.auto_settle_off,
    }
}

pub(crate) fn thread_undo(action: BridgeThreadUndo, before: BridgeThreadPlacement) -> ThreadChange {
    let ms = |at: Option<i64>| at.and_then(|at| u64::try_from(at).ok());
    ThreadChange::Undo {
        action: match action {
            BridgeThreadUndo::Settle => Undoable::Settle,
            BridgeThreadUndo::Snooze => Undoable::Snooze,
            BridgeThreadUndo::Unpin => Undoable::Unpin,
        },
        before: Placement {
            pinned: before.pinned,
            pin_order_key: before.pin_order_key,
            created_ms: ms(before.created_ms),
            inbox_ms: ms(before.inbox_ms),
            sent_ms: ms(before.sent_ms),
            working: before.working,
            working_since_ms: ms(before.working_since_ms),
            settled: before.settled,
            settled_ms: ms(before.settled_ms),
            snoozed_until_ms: ms(before.snoozed_until_ms),
            raised_hand: before.raised_hand,
            completed_run: before.completed_run,
            active_order_key: before.active_order_key,
            ordered: before.ordered,
            unsettled_ms: ms(before.unsettled_ms),
            snoozed_ms: ms(before.snoozed_ms),
            raised_ms: ms(before.raised_ms),
        },
    }
}

fn thread_pull_request(pull: ThreadPullRequest) -> BridgeThreadPullRequest {
    BridgeThreadPullRequest {
        number: int(pull.number),
        state: match pull.state {
            PullRequestState::Open => BridgePullRequestState::Open,
            PullRequestState::Draft => BridgePullRequestState::Draft,
            PullRequestState::Merged => BridgePullRequestState::Merged,
            PullRequestState::Closed => BridgePullRequestState::Closed,
        },
        checks: match pull.checks {
            ChecksState::Passing => BridgeChecksState::Passing,
            ChecksState::Failing => BridgeChecksState::Failing,
            ChecksState::Running => BridgeChecksState::Running,
            ChecksState::None => BridgeChecksState::None,
        },
    }
}

pub(crate) fn thread_change(change: BridgeThreadChange) -> ThreadChange {
    match change {
        BridgeThreadChange::Pin => ThreadChange::Pin,
        BridgeThreadChange::Unpin => ThreadChange::Unpin,
        BridgeThreadChange::Settle => ThreadChange::Settle,
        BridgeThreadChange::Unsettle => ThreadChange::Unsettle,
        BridgeThreadChange::Unsnooze => ThreadChange::Unsnooze,
        BridgeThreadChange::MarkUnread => ThreadChange::MarkUnread,
        BridgeThreadChange::RegenerateTitle => ThreadChange::RegenerateTitle,
        BridgeThreadChange::AutoSettle => ThreadChange::AutoSettle(true),
        BridgeThreadChange::NeverAutoSettle => ThreadChange::AutoSettle(false),
        BridgeThreadChange::TurnIntoProject => ThreadChange::TurnIntoProject,
    }
}

fn placement(placement: Placement) -> BridgeThreadPlacement {
    BridgeThreadPlacement {
        pinned: placement.pinned,
        pin_order_key: placement.pin_order_key,
        created_ms: placement.created_ms.map(int),
        inbox_ms: placement.inbox_ms.map(int),
        sent_ms: placement.sent_ms.map(int),
        working: placement.working,
        working_since_ms: placement.working_since_ms.map(int),
        settled: placement.settled,
        settled_ms: placement.settled_ms.map(int),
        snoozed_until_ms: placement.snoozed_until_ms.map(int),
        raised_hand: placement.raised_hand,
        active_order_key: placement.active_order_key,
        completed_run: placement.completed_run,
        ordered: placement.ordered,
        unsettled_ms: placement.unsettled_ms.map(int),
        snoozed_ms: placement.snoozed_ms.map(int),
        raised_ms: placement.raised_ms.map(int),
    }
}

fn thread_state(state: ThreadState) -> BridgeThreadState {
    match state {
        ThreadState::PendingApproval => BridgeThreadState::PendingApproval,
        ThreadState::AwaitingInput => BridgeThreadState::AwaitingInput,
        ThreadState::NeedsYou => BridgeThreadState::NeedsYou,
        ThreadState::SettingUp => BridgeThreadState::SettingUp,
        ThreadState::Working => BridgeThreadState::Working,
        ThreadState::Connecting => BridgeThreadState::Connecting,
        ThreadState::Waiting => BridgeThreadState::Waiting,
        ThreadState::Limited => BridgeThreadState::Limited,
        ThreadState::Failed => BridgeThreadState::Failed,
        ThreadState::PlanReady => BridgeThreadState::PlanReady,
        ThreadState::Completed => BridgeThreadState::Completed,
    }
}

pub(crate) fn git_status(status: GitStatus) -> BridgeGitStatus {
    BridgeGitStatus {
        repository: status.repository,
        branch: status.branch,
        default_branch: status.default_branch,
        remote: status.remote,
        provider: status.provider,
        changes: status
            .changes
            .into_iter()
            .map(|f| BridgeFileChange {
                shown: visible_name(&f.path),
                path: f.path,
                status: BridgeChangeStatus::Modified,
                added: int(f.added),
                removed: int(f.removed),
            })
            .collect(),
        working_added: int(status.working_tree_lines.added),
        working_removed: int(status.working_tree_lines.removed),
        branch_base: status
            .branch_changes
            .as_ref()
            .and_then(|b| b.base.as_deref())
            .map(visible_name),
        branch_added: status
            .branch_changes
            .as_ref()
            .map_or(0, |b| int(b.lines.added)),
        branch_removed: status
            .branch_changes
            .as_ref()
            .map_or(0, |b| int(b.lines.removed)),
        upstream: status.upstream,
        ahead: int(status.ahead),
        behind: int(status.behind),
        ahead_of_default: status.ahead_of_default.map(int),
        pull_request: status.pull_request.map(|p| BridgeBranchPullRequest {
            number: int(p.number),
            title: visible_name(&p.title),
            url: p.url,
            state: p.state,
            draft: p.draft,
            base: visible_name(&p.base),
        }),
    }
}

pub(crate) fn pull_request_detail(detail: PullRequestDetail) -> BridgePullRequestDetail {
    let can = detail.abilities.clone().mirror();
    let fix_prompt = visible(&detail.fix_prompt());
    let resolve_prompt = visible(&detail.resolve_prompt());
    BridgePullRequestDetail {
        number: int(detail.number),
        title: visible_name(&detail.title),
        body: visible_lines(&detail.body),
        raw_title: Some(detail.title),
        raw_body: Some(detail.body),
        author: detail.author.as_deref().map(visible_name),
        viewer: detail.viewer.as_deref().map(visible_name),
        reviewers: Some(detail.reviewers.iter().map(|r| visible_name(r)).collect()),
        labels: Some(detail.labels.mirror()),
        review_decision: detail.review_decision,
        can: Some(can),
        url: detail.url,
        state: detail.state,
        draft: detail.draft,
        base: visible_name(&detail.base),
        head: visible_name(&detail.head),
        conflicting: detail.conflicting,
        files: int(detail.files),
        added: int(detail.lines.added),
        removed: int(detail.lines.removed),
        checks: detail.checks.into_iter().map(pull_request_check).collect(),
        checks_state: detail.checks_state,
        checks_summary: detail.checks_summary,
        action: detail.action,
        merge_method: detail.merge_method,
        merge_methods: detail.merge_methods,
        default_merge_method: detail.default_merge_method,
        auto_merge: detail.auto_merge,
        auto_merge_method: detail.auto_merge_method,
        head_sha: detail.head_sha,
        edit_comment: detail.abilities.edit_comment,
        fix_prompt,
        resolve_prompt,
        actions: detail.abilities.actions,
        update_methods: detail.abilities.update_methods,
        behind_by: detail.abilities.behind_by.map(int),
        viewed_files: detail.abilities.viewed_files,
        inline_comment: detail.abilities.inline_comment,
        range_comment: detail.abilities.range_comment,
        reply: detail.abilities.reply,
        resolve: detail.abilities.resolve,
    }
}

pub(crate) fn thread_comment(comment: ThreadComment) -> BridgeThreadComment {
    BridgeThreadComment {
        id: comment.id,
        author: comment.author.as_deref().map(visible_name),
        body: visible_lines(&comment.body),
        at: comment.at,
        can_edit: comment.can_edit,
        reactions: Some(comment.reactions.mirror()),
    }
}

pub(crate) fn review_guide(state: ReviewGuideState) -> BridgeReviewGuide {
    BridgeReviewGuide {
        guide: state.guide.map(|guide| BridgeGuide {
            head_sha: guide.head_sha,
            generated_at: guide.generated_at,
            stops: guide.stops.into_iter().map(guide_stop).collect(),
        }),
        run: state.run.map(|run| match run {
            GuideRun::Running {
                head_sha,
                started_at,
            } => BridgeGuideRun {
                failed: false,
                head_sha,
                at: started_at,
                detail: None,
            },
            GuideRun::Failed {
                head_sha,
                failed_at,
                detail,
            } => BridgeGuideRun {
                failed: true,
                head_sha,
                at: failed_at,
                detail: detail.as_deref().map(visible_lines),
            },
        }),
        current_head_sha: state.current_head_sha,
    }
}

fn guide_stop(stop: GuideStop) -> BridgeGuideStop {
    BridgeGuideStop {
        title: visible_name(&stop.title),
        summary: visible_lines(&stop.summary),
        attention_kind: stop
            .attention
            .as_ref()
            .map(|attention| attention.kind.clone()),
        attention_note: stop
            .attention
            .as_ref()
            .map(|attention| visible_lines(&attention.note)),
        excerpts: stop
            .excerpts
            .into_iter()
            .map(|excerpt| BridgeGuideExcerpt {
                path: visible_name(&excerpt.path),
                key: excerpt.path,
                side: excerpt.side,
                start: int(excerpt.start),
                end: int(excerpt.end),
                caption: visible_lines(&excerpt.caption),
            })
            .collect(),
        files: stop
            .files
            .into_iter()
            .map(|file| BridgeGuideFile {
                path: visible_name(&file.path),
                key: file.path,
                note: file.note.as_deref().map(visible_lines),
            })
            .collect(),
        notes: stop
            .notes
            .into_iter()
            .map(|note| BridgeGuideNote {
                path: visible_name(&note.path),
                key: note.path,
                line: int(note.line),
                title: visible_name(&note.title),
                body: visible_lines(&note.body),
            })
            .collect(),
        questions: stop
            .questions
            .iter()
            .map(|question| visible_lines(question))
            .collect(),
    }
}

pub(crate) fn review_thread(thread: ReviewThread) -> BridgeReviewThread {
    BridgeReviewThread {
        id: thread.id,
        path: visible_name(&thread.path),
        key: thread.path,
        line: thread.line.map(int),
        side: thread.side,
        resolved: thread.resolved,
        outdated: thread.outdated,
        comments: thread.comments.into_iter().map(thread_comment).collect(),
        comment_count: int(thread.comment_count),
        more: thread.more,
        can_resolve: thread.can_resolve,
    }
}

pub(crate) fn file_asset(asset: FileAsset) -> BridgeFileAsset {
    BridgeFileAsset {
        mime_type: asset.mime_type,
        bytes: asset.bytes,
    }
}

pub(crate) fn pull_request_file(file: PullRequestFile) -> BridgePullRequestFile {
    BridgePullRequestFile {
        path: visible_name(&file.path),
        key: file.path,
        added: int(file.added),
        removed: int(file.removed),
        patch: visible_lines(&file.patch),
    }
}

pub(crate) fn timeline_event(event: TimelineEvent) -> BridgeTimelineEvent {
    BridgeTimelineEvent {
        oid: event.oid,
        at: event.at,
        kind: event.kind,
        author: event.author.map(|author| visible_name(&author)),
        text: visible(&event.text),
        state: event.state,
        id: event.id,
        reactions: Some(event.reactions.mirror()),
    }
}

pub(crate) fn pull_request_summary(summary: PullRequestSummary) -> BridgePullRequestSummary {
    BridgePullRequestSummary {
        number: int(summary.number),
        title: visible_name(&summary.title),
        url: summary.url,
        state: summary.state,
        draft: summary.draft,
        base: visible_name(&summary.base),
        head: visible_name(&summary.head),
        author: summary.author.map(|author| visible_name(&author)),
        updated: summary.updated,
        checks_state: summary.checks_state,
        review_decision: summary.review_decision,
        project: summary.project,
        repository: Some(visible_name(&summary.repository)),
        created: Some(summary.created),
        labels: Some(
            summary
                .labels
                .iter()
                .map(|label| visible_name(label))
                .collect(),
        ),
        review_requested: Some(summary.review_requested),
        conflicting: Some(summary.conflicting),
        authored: Some(summary.authored),
        lines: summary.lines.mirror(),
    }
}

fn pull_request_check(check: PullRequestCheck) -> BridgePullRequestCheck {
    BridgePullRequestCheck {
        name: visible_name(&check.name),
        status: check.status,
        description: check.description.map(|d| visible_name(&d)),
        url: check.url,
    }
}

pub(crate) fn diff_files(diff: &str) -> Vec<(BridgeFileChange, String)> {
    let starts: Vec<usize> = diff
        .match_indices("diff --git ")
        .map(|(at, _)| at)
        .filter(|&at| at == 0 || diff.as_bytes()[at - 1] == b'\n')
        .collect();
    starts
        .iter()
        .enumerate()
        .map(|(index, &start)| {
            let end = starts.get(index + 1).copied().unwrap_or(diff.len());
            let patch = &diff[start..end];
            let section = &patch["diff --git ".len()..];
            let header = section.lines().next().unwrap_or_default();
            let path = path_of(header, section);
            let status = if section.contains("\nnew file mode") {
                BridgeChangeStatus::Added
            } else if section.contains("\ndeleted file mode") {
                BridgeChangeStatus::Deleted
            } else if section.contains("\nrename from ") {
                BridgeChangeStatus::Renamed
            } else {
                BridgeChangeStatus::Modified
            };
            let lines = section.lines().skip_while(|l| !l.starts_with("@@"));
            let (mut added, mut removed) = (0, 0);
            for line in lines {
                if line.starts_with('+') {
                    added += 1;
                } else if line.starts_with('-') {
                    removed += 1;
                }
            }
            (
                BridgeFileChange {
                    shown: visible_name(&path),
                    path,
                    status,
                    added,
                    removed,
                },
                visible_lines(patch),
            )
        })
        .collect()
}

pub(crate) fn diff_sections(diff: TurnDiff) -> Vec<(BridgeDiffSection, Vec<String>)> {
    let own = BridgeDiffSection {
        repository_path: None,
        name: String::new(),
        folder: String::new(),
        files: Vec::new(),
    };
    let others = diff.repositories.into_iter().map(|repository| {
        let folder = match repository.relative_path.as_str() {
            "." => String::new(),
            folder => folder.to_owned(),
        };
        let section = BridgeDiffSection {
            repository_path: Some(repository.repository_path),
            name: visible_name(&repository.name),
            folder,
            files: Vec::new(),
        };
        (section, repository.diff)
    });
    std::iter::once((own, diff.diff))
        .chain(others)
        .filter_map(|(mut section, diff)| {
            let mut patches = Vec::new();
            for (mut file, patch) in diff_files(&diff) {
                if !section.folder.is_empty() {
                    file.path = format!("{}/{}", section.folder, file.path);
                    file.shown = visible_name(&file.path);
                }
                section.files.push(file);
                patches.push(patch);
            }
            section.folder = visible_name(&section.folder);
            (!section.files.is_empty()).then_some((section, patches))
        })
        .collect()
}

pub(crate) fn local_servers(servers: Vec<LocalServer>) -> Vec<BridgeLocalServer> {
    servers
        .into_iter()
        .map(|server| BridgeLocalServer {
            host: visible_name(&server.host),
            port: int(server.port),
            url: server.url,
            process: server.process.map(|name| visible_name(&name)),
            pid: server.pid.map(int),
            terminal: server.terminal,
        })
        .collect()
}

pub(crate) fn repositories(repositories: Vec<Repository>) -> Vec<BridgeRepository> {
    repositories
        .into_iter()
        .map(|repository| BridgeRepository {
            name: repository.name,
            repository_path: repository.repository_path,
            cwd: repository.cwd,
            branch: repository.branch,
            is_repository: repository.is_repository,
            changed_files: int(repository.changed_files),
            insertions: int(repository.insertions),
            deletions: int(repository.deletions),
            pull_request: repository.pull_request.map(int),
        })
        .collect()
}

pub(crate) fn project_scripts(scripts: Vec<ProjectScript>) -> Vec<BridgeProjectScript> {
    scripts
        .into_iter()
        .map(|script| BridgeProjectScript {
            id: script.id,
            name: script.name,
            icon: script.icon,
            command: script.command,
        })
        .collect()
}

pub(crate) fn automations(tasks: Vec<Automation>) -> Vec<BridgeAutomation> {
    tasks.into_iter().map(automation).collect()
}

pub(crate) fn automation(task: Automation) -> BridgeAutomation {
    BridgeAutomation {
        id: task.id,
        title: visible_name(&task.title),
        schedule: BridgeSchedule {
            kind: match task.schedule.kind {
                ScheduleKind::Interval => BridgeScheduleKind::Interval,
                ScheduleKind::FixedTime => BridgeScheduleKind::FixedTime,
                ScheduleKind::Once => BridgeScheduleKind::Once,
                ScheduleKind::Webhook => BridgeScheduleKind::Webhook,
            },
            every_ms: task.schedule.every_ms.map(int),
            time_of_day: task.schedule.time_of_day.map(|time| visible_name(&time)),
            weekdays: task.schedule.weekdays.into_iter().map(int).collect(),
            run_at: task.schedule.run_at,
        },
        enabled: task.enabled,
        next_run_ms: task.next_run_ms.map(int),
        last_run: match task.last_run {
            RunStatus::Never => BridgeRunStatus::Never,
            RunStatus::Queued => BridgeRunStatus::Queued,
            RunStatus::Running => BridgeRunStatus::Running,
            RunStatus::Succeeded => BridgeRunStatus::Succeeded,
            RunStatus::Failed => BridgeRunStatus::Failed,
        },
        blocked_by_policy: task.blocked_by_policy.map(|reason| visible(&reason)),
        delivery: task.delivery.mirror(),
    }
}

pub(crate) fn lineage(lineage: Lineage) -> BridgeLineage {
    BridgeLineage {
        rows: lineage.rows.into_iter().map(lineage_row).collect(),
        running: int(lineage.running),
        side_chats_running: int(lineage.side_chats_running),
        can_disconnect: lineage.can_disconnect,
        merge_target_title: lineage.merge_target_title.map(|title| visible_name(&title)),
        merge_ready: lineage.merge_ready,
        can_merge: lineage.can_merge,
        subagents: lineage.subagents.into_iter().map(subagent).collect(),
    }
}

fn subagent(row: SubagentRow) -> BridgeSubagent {
    BridgeSubagent {
        key: row.key,
        depth: int(row.depth),
        thread_id: row.thread,
        title: visible_name(&row.title),
        state: match row.state {
            SubagentState::Queued => BridgeSubagentState::Queued,
            SubagentState::Running => BridgeSubagentState::Running,
            SubagentState::Waiting => BridgeSubagentState::Waiting,
            SubagentState::Done => BridgeSubagentState::Done,
            SubagentState::Failed => BridgeSubagentState::Failed,
            SubagentState::Stopped => BridgeSubagentState::Stopped,
            SubagentState::Idle => BridgeSubagentState::Idle,
        },
        ask: row.ask.map(|ask| match ask {
            SubagentAsk::Approval => BridgeSubagentAsk::Approval,
            SubagentAsk::Input => BridgeSubagentAsk::Input,
        }),
        children: int(row.children),
        workflow: row.workflow,
        phase: row.phase.map(|phase| visible_name(&phase)),
        cached: row.cached,
        place: row.place.map(|place| visible_name(&place)),
        place_environment: row.place_environment,
        place_thread: row.place_thread,
        model: row.model.map(|model| visible_name(&model)),
        branch: row.branch.map(|branch| visible_name(&branch)),
        detail: row.detail.map(|detail| visible_name(&detail)),
        started_ms: row.started_ms.map(int),
        ended_ms: row.ended_ms.map(int),
        updated_ms: row.updated_ms.map(int),
        stop: row.stop,
    }
}

fn lineage_row(row: LineageRow) -> BridgeLineageRow {
    BridgeLineageRow {
        thread_id: row.thread,
        relation: match row.relation {
            Relation::ContextTransfer => BridgeLineageRelation::ContextTransfer,
            Relation::Subagent => BridgeLineageRelation::Subagent,
            Relation::ParentAgent => BridgeLineageRelation::ParentAgent,
            Relation::Fork => BridgeLineageRelation::Fork,
            Relation::ParentThread => BridgeLineageRelation::ParentThread,
            Relation::SideChat => BridgeLineageRelation::SideChat,
        },
        group: match row.group {
            Group::Related => BridgeLineageGroup::Related,
            Group::Active => BridgeLineageGroup::Active,
            Group::Previous => BridgeLineageGroup::Previous,
            Group::SideChats => BridgeLineageGroup::SideChats,
        },
        title: visible_name(&row.title),
        status: row.status.map(|status| visible_name(&status)),
        status_label: row.status_label,
        failed: row.failed,
        started_ms: row.started_ms.map(int),
        ended_ms: row.ended_ms.map(int),
        merge_target: row.merge_target,
        stop_subagent: row.stop_subagent,
    }
}

pub(crate) fn usage_limits(limits: UsageLimits) -> BridgeUsageLimits {
    BridgeUsageLimits {
        notice: limits.notice.map(|notice| visible(&notice)),
        needs_access: limits.needs_access,
        windows: limits
            .windows
            .into_iter()
            .map(|window| BridgeUsageWindow {
                id: window.id,
                kind: window.kind,
                used_percent: window.used_percent,
                duration_mins: window.duration_mins.map(int),
                window_end_ms: window.window_end_ms.map(int),
                label: visible_name(&window.label),
                remaining_percent: window.remaining_percent,
                resets_at_ms: window.resets_at_ms.map(int),
                pace: window.pace.map(|pace| match pace {
                    Pace::Ahead => BridgePace::Ahead,
                    Pace::On => BridgePace::On,
                    Pace::Under => BridgePace::Under,
                }),
                window_left_percent: window.window_left_percent,
            })
            .collect(),
    }
}

pub(crate) fn host_resources(load: HostResources) -> BridgeHostResources {
    BridgeHostResources {
        cpu_utilization: load.cpu_utilization,
        cpu_count: int(load.cpu_count),
        available_memory_bytes: int(load.available_memory_bytes),
        total_memory_bytes: int(load.total_memory_bytes),
        disk_free_bytes: load.disk_free_bytes.map(int),
        disk_total_bytes: load.disk_total_bytes.map(int),
    }
}

fn path_of(header: &str, section: &str) -> String {
    let moved = section.lines().find_map(|l| {
        l.strip_prefix("rename to ")
            .or_else(|| l.strip_prefix("copy to "))
    });
    if let Some(to) = moved {
        return unquote(to).map_or_else(|| to.to_owned(), |(path, _)| path);
    }
    let second = match unquote(header) {
        Some((_, rest)) => rest.strip_prefix(' '),
        None => header.find('"').and_then(|at| header.get(at..)),
    };
    if let Some(second) = second {
        let decoded = unquote(second).map_or_else(|| second.to_owned(), |(path, _)| path);
        return decoded.strip_prefix("b/").unwrap_or(&decoded).to_owned();
    }
    let half = header.len().saturating_sub(1) / 2;
    match (header.get(..half), header.get(half + 1..)) {
        (Some(a), Some(b)) if a.strip_prefix("a/") == b.strip_prefix("b/") => {
            b.get(2..).unwrap_or_default().to_owned()
        }
        _ => header
            .rsplit_once(" b/")
            .map(|(_, b)| b.to_owned())
            .unwrap_or_default(),
    }
}

fn unquote(text: &str) -> Option<(String, &str)> {
    let body = text.strip_prefix('"')?.as_bytes();
    let mut decoded = Vec::with_capacity(body.len());
    let mut index = 0;
    while let Some(&byte) = body.get(index) {
        index += 1;
        match byte {
            b'"' => {
                let rest = &text[index + 1..];
                return Some((String::from_utf8_lossy(&decoded).into_owned(), rest));
            }
            b'\\' => {
                let escaped = *body.get(index)?;
                index += 1;
                decoded.push(match escaped {
                    b'a' => 0x07,
                    b'b' => 0x08,
                    b'f' => 0x0c,
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b't' => b'\t',
                    b'v' => 0x0b,
                    b'"' | b'\\' => escaped,
                    b'0'..=b'3' => {
                        let digits = body.get(index - 1..index + 2)?;
                        index += 2;
                        u8::from_str_radix(std::str::from_utf8(digits).ok()?, 8).ok()?
                    }
                    _ => return None,
                });
            }
            _ => decoded.push(byte),
        }
    }
    None
}
