use super::test_support::{session_home_path, workspace_copy};
use crate::runtime::{
    failures::runtime_failure_for_tool_error,
    session::run_flow,
    types::{EmitMode, RunOutput, RuntimeError, terminal_failure_reason},
    validate::validate_session_log_text,
};
use proto::{EventEnvelope, EventType};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

fn validated_events(output: &RunOutput) -> Vec<EventEnvelope> {
    validate_session_log_text(
        Path::new("negative.jsonl"),
        &output.session_id,
        &output.stdout,
    )
    .expect("negative stream validates")
}

fn count(events: &[EventEnvelope], event_type: EventType) -> usize {
    events
        .iter()
        .filter(|event| event.event_type == event_type)
        .count()
}

#[test]
fn sandbox_denial_follows_resolved_operation_not_flow_identity() {
    let workspace = workspace_copy("negative");
    let flow_path = session_home_path().join("registry/flows/negative-write.yaml");
    let source = fs::read_to_string(&flow_path).expect("flow fixture readable");
    fs::write(
        &flow_path,
        source
            .replace("id: negative-write", "id: custom-denied-write")
            .replace("name: NegativeWrite", "name: RenamedNegativeWrite"),
    )
    .expect("flow fixture rewritten");

    let output = run_flow(&workspace, "custom-denied-write", EmitMode::Jsonl)
        .expect("renamed negative operation runs");

    assert!(output.failed);
    assert!(output.stdout.contains("\"reason\":\"write_denied\""));
    assert!(
        output
            .stdout
            .contains("\"flow_definition_id\":\"custom-denied-write\"")
    );
    assert!(
        output
            .stdout
            .contains("\"flow_name\":\"RenamedNegativeWrite\"")
    );
}

#[test]
fn negative_write_reaches_tool_dispatch_before_denial() {
    let workspace = workspace_copy("negative");

    let output = run_flow(&workspace, "negative-write", EmitMode::Jsonl)
        .expect("sandbox denial produces a valid stream");
    let events = validated_events(&output);

    assert!(output.failed);
    assert!(!workspace.join("out/forbidden.txt").exists());
    let event_index = |event_type| {
        events
            .iter()
            .position(|event| event.event_type == event_type)
            .unwrap_or_else(|| panic!("{event_type:?} is emitted"))
    };
    let phase_entered = event_index(EventType::PhaseEntered);
    let tool_started = event_index(EventType::ToolStarted);
    let tool_failed = event_index(EventType::ToolFailed);

    assert!(phase_entered < tool_started);
    assert!(tool_started < tool_failed);
    assert_eq!(
        events[tool_started].payload["tool_id"].as_str(),
        Some("negative-tool")
    );
    assert_eq!(
        events[tool_failed].payload["tool_id"].as_str(),
        Some("negative-tool")
    );
    assert_eq!(count(&events, EventType::ToolCompleted), 0);
    assert_eq!(terminal_failure_reason(&events), Some("write_denied"));
    assert_eq!(count(&events, EventType::Error), 1);
    assert_eq!(count(&events, EventType::ToolFailed), 1);
    assert_eq!(count(&events, EventType::FlowFailed), 1);
}

#[test]
fn runtime_failure_maps_only_denials_to_their_reason() {
    let denied = |reason| RuntimeError::Denied {
        reason,
        message: "denied".to_owned(),
    };
    for (error, expected) in [
        (
            denied(core_policy::DenyReasonCode::WriteDenied),
            Some(core_policy::DenyReasonCode::WriteDenied.as_str()),
        ),
        (
            denied(core_policy::DenyReasonCode::SymlinkEscapeDenied),
            Some(core_policy::DenyReasonCode::SymlinkEscapeDenied.as_str()),
        ),
        (
            RuntimeError::Io {
                path: PathBuf::from("out/file"),
                source: io::Error::from(io::ErrorKind::PermissionDenied),
            },
            None,
        ),
        (
            RuntimeError::Protocol("protected path denied".to_owned()),
            None,
        ),
    ] {
        assert_eq!(
            runtime_failure_for_tool_error(&error, "tool").map(|failure| failure.reason),
            expected.map(str::to_owned),
            "{error}"
        );
    }
}
