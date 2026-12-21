use meta_harness_core::{
    BackgroundKind, BackgroundTask, ChatEvent, ChatEventKind, ChatEventState, FileOperation,
    LimitPause, MediaSize, RunPhase, ThreadActivity, ToolAction, ToolUse, visible, visible_name,
};

use super::{mirrors, same_kinds};
use crate::api::timeline::{
    BridgeBackgroundKind, BridgeBackgroundTask, BridgeChatEvent, BridgeChatEventKind,
    BridgeChatEventState, BridgeFileOperation, BridgeLimitPause, BridgeMediaSize, BridgeRunPhase,
    BridgeThreadActivity, BridgeToolAction, BridgeToolUse,
};

same_kinds! {
    BridgeToolAction = ToolAction {
        Other, Read, Edit, Command, FileSearch, CodeSearch, WebSearch,
    }
    BridgeFileOperation = FileOperation { Create, Edit }
    BridgeChatEventKind = ChatEventKind {
        Other, Compaction, Interrupted, Handoff, Fork, ForkedFrom, ThreadCreated, Subagent,
        Notification, Questions,
    }
    BridgeChatEventState = ChatEventState {
        Queued, Running, Waiting, Idle, Completed, Failed, Stopped,
    }
    BridgeRunPhase = RunPhase { PreparingWorktree, Compacting }
    BridgeBackgroundKind = BackgroundKind { Subagent, Command, Monitor, Task }
}

fn name(value: Option<String>) -> Option<String> {
    value.map(|value| visible_name(&value))
}

fn prose(value: Option<String>) -> Option<String> {
    value.map(|value| visible(&value))
}

mirrors! {
    (used: ToolUse) -> BridgeToolUse {
        action, files, operation, label: name(used.label), program, tool, act,
        source: name(used.source), integration,
    }
    (event: ChatEvent) -> BridgeChatEvent {
        kind, state, title: name(event.title), note: prose(event.note), thread,
        tokens_before: event.tokens.and_then(|(before, _)| i64::try_from(before).ok()),
        tokens_after: event.tokens.and_then(|(_, after)| i64::try_from(after).ok()),
        from, to, source,
    }
    (size: MediaSize) -> BridgeMediaSize { source, width, height }
    (task: BackgroundTask) -> BridgeBackgroundTask {
        id, kind, label: name(task.label), progress: name(task.progress), thread, awaited,
        needs_you, started_ms,
    }
    (limit: LimitPause) -> BridgeLimitPause {
        reset_ms, schedulable, resumes_ms, snoozed,
        items: limit.items.into_iter().map(|item| i64::try_from(item.0).unwrap_or(i64::MAX)).collect(),
    }
    (activity: ThreadActivity) -> BridgeThreadActivity { phase, background, limit }
}
