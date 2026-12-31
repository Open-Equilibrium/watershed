use meta_harness_core::{ChatEvent, LimitPause, ThreadActivity, ToolUse};

use super::mirrors;
use super::visible::Visible;
use crate::api::timeline::{
    BridgeChatEvent, BridgeLimitPause, BridgeThreadActivity, BridgeToolUse,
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
    (limit: LimitPause) -> BridgeLimitPause {
        reset_ms, schedulable, resumes_ms, snoozed,
        items: limit.items.into_iter().map(|item| i64::try_from(item.0).unwrap_or(i64::MAX)).collect(),
    }
    (activity: ThreadActivity) -> BridgeThreadActivity {
        phase, background, limit, suggestion, compact_first, setup, failure,
    }
}
