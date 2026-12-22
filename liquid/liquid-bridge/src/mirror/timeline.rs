use meta_harness_core::{
    BackgroundKind, BackgroundTask, ChatEvent, ChatEventKind, ChatEventState, FileOperation,
    HandoffRequest, LimitPause, MediaSize, RunPhase, ThreadActivity, ToolAction, ToolUse,
};

use super::visible::Visible;
use super::{mirrors, same_kinds};
use crate::api::timeline::{
    BridgeBackgroundKind, BridgeBackgroundTask, BridgeChatEvent, BridgeChatEventKind,
    BridgeChatEventState, BridgeFileOperation, BridgeHandoffRequest, BridgeLimitPause,
    BridgeMediaSize, BridgeRunPhase, BridgeThreadActivity, BridgeToolAction, BridgeToolUse,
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
    (activity: ThreadActivity) -> BridgeThreadActivity { phase, background, limit }
}
