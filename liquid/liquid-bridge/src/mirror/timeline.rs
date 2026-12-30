use meta_harness_core::{
    BackgroundTask, ChatEvent, CompactFirst, HandoffRequest, LimitPause, MediaSize,
    PromptSuggestion, SetupScript, SetupStage, ThreadActivity, ThreadFailure, ToolUse,
    WorktreeSetup,
};

use super::visible::Visible;
use super::{mirrors};
use crate::api::timeline::{
    BridgeBackgroundTask, BridgeChatEvent, BridgeCompactFirst, BridgeHandoffRequest,
    BridgeLimitPause, BridgeMediaSize, BridgePromptSuggestion, BridgeSetupScript, BridgeSetupStage,
    BridgeThreadActivity, BridgeThreadFailure, BridgeToolUse, BridgeWorktreeSetup,
};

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
        phase, background, limit, suggestion, compact_first, setup, failure,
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
