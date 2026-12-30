use crate::event::{ItemDetail, ItemKind, ItemStatus};
use crate::thread::record::{describe, status_of};
use serde_json::{Value, json};

fn used(item: &Value) -> Value {
    let Some((_, ItemDetail::Tool { used, .. })) = describe(item) else {
        panic!("{item} is a tool call");
    };
    json!(used)
}

fn told(item: &Value) -> Value {
    let Some((ItemKind::Event, ItemDetail::Event(event))) = describe(item) else {
        panic!("{item} is an event");
    };
    json!(event)
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, value)| !value.is_null() && **value != json!([]))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

#[test]
fn a_tool_call_says_what_it_did_and_to_which_files() {
    for (item, says) in [
        (
            json!({"type": "command_execution", "input": "/bin/zsh -lc 'cargo test'", "description": "Run the tests"}),
            json!({"action": "Command", "label": "Run the tests", "program": "cargo"}),
        ),
        (
            json!({"type": "file_change", "fileName": "a.rs", "changes": [{"path": "src/a.rs", "operation": "add"}]}),
            json!({"action": "Edit", "files": ["src/a.rs"], "operation": "Create"}),
        ),
        (
            json!({"type": "file_change", "fileName": "a.rs", "operation": "update"}),
            json!({"action": "Edit", "files": ["a.rs"], "operation": "Edit"}),
        ),
        (
            json!({"type": "file_change", "fileName": "a.rs",
                "changes": [{"path": "b.rs", "oldPath": "a.rs", "operation": "update"}]}),
            json!({"action": "Edit", "files": ["b.rs"]}),
        ),
        (
            json!({"type": "file_change", "fileName": "a.rs", "changes": [{"path": "a.rs"}, {"path": "b.rs"}]}),
            json!({"action": "Edit", "files": ["a.rs", "b.rs"]}),
        ),
        (
            json!({"type": "dynamic_tool", "toolName": "Read", "input": {"file_path": "/w/a.rs"}}),
            json!({"action": "Read", "files": ["/w/a.rs"], "tool": "Read"}),
        ),
        (
            json!({"type": "dynamic_tool", "toolName": "Grep", "input": {"pattern": "needle", "path": "/w/src"}}),
            json!({"action": "CodeSearch", "label": "Searched needle in src", "tool": "Grep"}),
        ),
        (
            json!({"type": "dynamic_tool", "toolName": "Skill", "input": {"skill": "git"}}),
            json!({"action": "Other", "label": "Skill: git", "tool": "Skill"}),
        ),
        (
            json!({"type": "dynamic_tool", "toolName": "mcp__x__read", "title": "Read mail", "input": {"action": "open"},
                "toolSource": {"kind": "integration", "name": "Mail"}}),
            json!({"action": "Other", "label": "Read mail", "tool": "mcp__x__read", "act": "open",
                "source": "Mail", "integration": true}),
        ),
        (
            json!({"type": "file_search", "pattern": "*.rs", "title": "Searched files *.rs in src"}),
            json!({"action": "FileSearch", "label": "Searched files *.rs in src"}),
        ),
        (
            json!({"type": "web_search", "patterns": ["tide", "moon"]}),
            json!({"action": "WebSearch", "label": "tide, moon"}),
        ),
        (
            json!({"type": "web_search", "title": "grep docs"}),
            json!({"action": "CodeSearch", "label": "grep docs"}),
        ),
    ] {
        assert_eq!(used(&item), says, "{item}");
    }
    let declined = json!({"status": "cancelled", "toolNonExecutionKind": "declined"});
    assert_eq!(status_of(&declined), ItemStatus::Declined);
}

#[test]
fn what_happened_between_turns_is_an_event_and_an_unknown_kind_keeps_its_name() {
    for (item, says) in [
        (
            json!({"type": "compaction", "status": "completed", "beforeTokenCount": 900, "afterTokenCount": 90}),
            json!({"kind": "Compaction", "state": "Completed", "tokens": [900, 90]}),
        ),
        (
            json!({"type": "run_interrupt_result", "status": "completed", "message": "Stopped by user"}),
            json!({"kind": "Interrupted", "state": "Completed", "note": "Stopped by user"}),
        ),
        (
            json!({"type": "handoff", "status": "completed", "fromProviderInstanceIds": ["codex"],
                "fromModelSelections": [{"instanceId": "codex", "model": "gpt"}],
                "toProviderInstanceId": "claude", "toModel": "opus"}),
            json!({"kind": "Handoff", "state": "Completed", "from": ["gpt"], "to": "opus"}),
        ),
        (
            json!({"type": "fork", "status": "completed", "targetThreadId": "t2",
                "source": {"type": "run", "threadId": "t1", "runId": "r"}}),
            json!({"kind": "ForkedFrom", "state": "Completed", "thread": "t1"}),
        ),
        (
            json!({"type": "fork", "status": "completed", "targetThreadId": "t2", "source": {"type": "node"}}),
            json!({"kind": "Fork", "state": "Completed", "thread": "t2"}),
        ),
        (
            json!({"type": "thread_created", "status": "completed", "title": "Docs", "targetThreadId": "t3"}),
            json!({"kind": "ThreadCreated", "state": "Completed", "title": "Docs", "thread": "t3"}),
        ),
        (
            json!({"type": "subagent", "status": "running", "title": "/root/a/map_the_repo", "childThreadId": "t4",
                "progress": "Reading", "result": null}),
            json!({"kind": "Subagent", "state": "Running", "title": "Map The Repo", "note": "Reading", "thread": "t4"}),
        ),
        (
            json!({"type": "subagent", "status": "failed", "title": "Subagent: Map", "childThreadId": null,
                "progress": "Reading", "result": "No access"}),
            json!({"kind": "Subagent", "state": "Failed", "title": "Map", "note": "No access"}),
        ),
        (
            json!({"type": "notification", "status": "completed", "summary": "Tests ended", "detail": "2 failed",
                "outcome": "failed", "source": {"kind": "command"}}),
            json!({"kind": "Notification", "state": "Failed", "title": "Tests ended", "note": "2 failed",
                "source": "command"}),
        ),
        (
            json!({"type": "user_input_request", "status": "completed",
                "questions": [{"id": "a", "options": [{"label": "Blue", "value": "b"}]}, {"id": "c", "options": []}],
                "questionAnswer": {"answers": {"a": "b", "c": ["x", "y"]}}}),
            json!({"kind": "Questions", "state": "Completed", "note": "Blue · x, y"}),
        ),
        (
            json!({"id": "ask", "type": "handoff_request", "status": "waiting", "title": "Move this thread",
                "handoffStatus": "pending", "environmentId": "b", "label": "Desk", "projectId": "p",
                "continuationPrompt": "Run the tests"}),
            json!({"kind": "HandoffRequest", "state": "Waiting", "title": "Move this thread", "to": "Desk",
                "note": "Run the tests", "source": "pending",
                "request": {"id": "ask", "environment": "b", "project": "p"}}),
        ),
        (
            json!({"id": "ask", "type": "handoff_request", "status": "waiting", "handoffStatus": "pending",
                "title": "Move this thread", "environmentId": "b", "label": "Desk", "projectId": "p",
                "continuationPrompt": "Run the tests", "inherited": true}),
            json!({"kind": "HandoffRequest", "state": "Waiting", "title": "Move this thread", "source": "pending"}),
        ),
        (
            json!({"id": "ask", "type": "handoff_request", "status": "completed", "handoffStatus": "accepted",
                "label": "Desk", "acceptedLabel": "Attic", "continuationPrompt": "Run the tests"}),
            json!({"kind": "HandoffRequest", "state": "Completed", "to": "Attic", "source": "accepted"}),
        ),
        (
            json!({"id": "ask", "type": "handoff_request", "status": "completed", "handoffStatus": "accepted",
                "acceptedLabel": "Attic", "failure": "Attic is offline"}),
            json!({"kind": "HandoffRequest", "state": "Failed", "to": "Attic", "note": "Attic is offline",
                "source": "accepted"}),
        ),
        (
            json!({"id": "ask", "type": "handoff_request", "status": "cancelled", "handoffStatus": "declined",
                "label": "Desk"}),
            json!({"kind": "HandoffRequest", "state": "Stopped", "source": "declined"}),
        ),
        (
            json!({"id": "ask", "type": "link_request", "status": "waiting", "title": "Link an environment",
                "linkStatus": "pending", "url": "https://desk.example.com/pair?token=x#token=y", "hint": "vps",
                "environmentId": "b", "label": "Bank", "reason": "To run\n\nthe tests there"}),
            json!({"kind": "LinkRequest", "state": "Waiting", "title": "Link an environment",
                "to": "https://desk.example.com/pair", "note": "To run the tests there", "source": "pending",
                "link": "ask"}),
        ),
        (
            json!({"id": "ask", "type": "link_request", "status": "waiting", "linkStatus": "pending", "hint": "vps",
                "reason": "To run the tests there"}),
            json!({"kind": "LinkRequest", "state": "Waiting", "to": "vps", "note": "To run the tests there",
                "source": "pending", "link": "ask"}),
        ),
        (
            json!({"id": "ask", "type": "link_request", "status": "waiting", "linkStatus": "pending", "hint": "vps",
                "reason": "To run the tests there", "inherited": true}),
            json!({"kind": "LinkRequest", "state": "Waiting", "to": "vps", "note": "To run the tests there",
                "source": "pending"}),
        ),
        (
            json!({"id": "ask", "type": "link_request", "status": "failed", "linkStatus": "failed",
                "environmentId": "b", "reason": "To run the tests there", "failure": "It refused"}),
            json!({"kind": "LinkRequest", "state": "Failed", "to": "b", "note": "It refused", "source": "failed"}),
        ),
        (
            json!({"type": "moon_phase", "status": "completed"}),
            json!({"kind": "Other", "state": "Completed", "title": "moon phase"}),
        ),
    ] {
        assert_eq!(told(&item), says, "{item}");
    }
    for silent in [
        json!({"type": "checkpoint"}),
        json!({"type": "run_interrupt_request", "message": "stop"}),
        json!({"type": "user_input_request", "status": "waiting", "questions": []}),
        json!({"type": "command_execution", "input": "Preparing workspace"}),
    ] {
        assert_eq!(describe(&silent), None, "{silent}");
    }
}
