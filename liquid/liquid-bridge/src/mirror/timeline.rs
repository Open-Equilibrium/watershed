use meta_harness_core::{
    BackgroundKind, BackgroundTask, ChatEvent, ChatEventKind, ChatEventState, CompactFirst,
    FileOperation, HandoffRequest, LimitPause, MediaSize, PromptSuggestion, RunPhase, SetupPhase,
    SetupScript, SetupStage, SetupStageKind, SetupStatus, ThreadActivity, ThreadFailure,
    ToolAction, ToolUse, WorktreeSetup,
};

use super::visible::Visible;
use super::{mirrors, same_kinds};
use crate::api::timeline::{
    BridgeBackgroundKind, BridgeBackgroundTask, BridgeChatEvent, BridgeChatEventKind,
    BridgeChatEventState, BridgeCompactFirst, BridgeFileOperation, BridgeHandoffRequest,
    BridgeLimitPause, BridgeMediaSize, BridgePromptSuggestion, BridgeRunPhase, BridgeSetupPhase,
    BridgeSetupScript, BridgeSetupStage, BridgeSetupStageKind, BridgeSetupStatus,
    BridgeThreadActivity, BridgeThreadFailure, BridgeToolAction, BridgeToolUse,
    BridgeWorktreeSetup,
};

same_kinds! {
    BridgeToolAction = ToolAction {
        Other, Read, Edit, Command, FileSearch, CodeSearch, WebSearch,
    }
    BridgeFileOperation = FileOperation { Create, Edit }
    BridgeChatEventKind = ChatEventKind {
        Other, Compaction, Interrupted, Handoff, Fork, ForkedFrom, ThreadCreated, Subagent,
        Notification, Questions, HandoffRequest, LinkRequest,
    }
    BridgeChatEventState = ChatEventState {
        Queued, Running, Waiting, Idle, Completed, Failed, Stopped,
    }
    BridgeRunPhase = RunPhase { PreparingWorktree, Compacting }
    BridgeBackgroundKind = BackgroundKind { Subagent, Command, Monitor, Task }
    BridgeSetupPhase = SetupPhase { Running, Done, Failed, Cancelled }
    BridgeSetupStageKind = SetupStageKind {
        CheckProject, Fetch, Checkout, Submodules, Script, Agent,
    }
    BridgeSetupStatus = SetupStatus { Pending, Running, Done, Skipped, Warning, Failed }
}

mirrors! {
    (used: ToolUse) -> BridgeToolUse {
        action, files: used.files.name(), operation, label: used.label.name(),
        program: used.program.name(), tool: used.tool.name(), act: used.act.name(),
        source: used.source.name(), integration,
    }
    (event: ChatEvent) -> BridgeChatEvent {
        kind, state, title: event.title.name(), note: event.note.text(), thread,
        tokens_before: event.tokens.and_then(|(before, _)| i64::try_from(before).ok()),
        tokens_after: event.tokens.and_then(|(_, after)| i64::try_from(after).ok()),
        from: event.from.name(), to: event.to.name(), source, request, link,
    }
    (request: HandoffRequest) -> BridgeHandoffRequest { id, environment, project }
    (size: MediaSize) -> BridgeMediaSize { source, width, height }
    (task: BackgroundTask) -> BridgeBackgroundTask {
        id, kind, label: task.label.name(), progress: task.progress.name(), thread, awaited,
        needs_you, started_ms,
    }
    (limit: LimitPause) -> BridgeLimitPause {
        reset_ms, schedulable, resumes_ms, snoozed,
        items: limit.items.into_iter().map(|item| i64::try_from(item.0).unwrap_or(i64::MAX)).collect(),
    }
    (activity: ThreadActivity) -> BridgeThreadActivity {
        phase, background, limit, suggestion, compact_first, setup, failure, revision,
    }
    (suggestion: PromptSuggestion) -> BridgePromptSuggestion {
        run, text: suggestion.text.lines(),
    }
    (compact: CompactFirst) -> BridgeCompactFirst { tokens, from_ms }
    (failure: ThreadFailure) -> BridgeThreadFailure {
        message: failure.message.lines(), detail: failure.detail.lines(), source,
    }
    (setup: WorktreeSetup) -> BridgeWorktreeSetup {
        phase, started_ms, ended_ms, branch: setup.branch.name(), base: setup.base.name(),
        worktree: setup.worktree.name(), script, stages, error: setup.error.lines(), handed_off,
    }
    (script: SetupScript) -> BridgeSetupScript {
        name: script.name.name(), command: script.command.lines(), terminal,
    }
    (stage: SetupStage) -> BridgeSetupStage {
        kind, status, started_ms, ended_ms, percent, detail: stage.detail.name(),
        tail: stage.tail.name(),
    }
}
