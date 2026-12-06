use super::{
    helpers::{base_event, event_line, flow_started_line, session_event_line},
    support::validate_appended_session_log_text,
    test_support::workspace_copy,
};
use crate::runtime::{
    event_writer::set_post_writer_finish_observer,
    session::run_flow,
    session_reading::SessionEventReader,
    types::{EmitMode, RuntimeError},
    validate::validate_session_log_text,
};
use proto::EventType;
use std::{fs, path::Path};

#[test]
fn run_jsonl_capture_uses_writer_accepted_stream_after_path_replacement() {
    let workspace = workspace_copy("smoke-flow");
    let accepted_path =
        crate::tests::helpers::workspace_session_dir(&workspace).join("smoke-flow.writer-accepted");
    let accepted_path_for_observer = accepted_path.clone();
    let replacement = "{\"forged\":\"run-path-replacement\"}\n";
    set_post_writer_finish_observer(move |path| {
        fs::rename(path.diagnostic_path(), &accepted_path_for_observer)
            .expect("writer-accepted run stream retained");
        fs::write(path.diagnostic_path(), replacement).expect("run path replaced");
    });

    let output = run_flow(&workspace, "smoke-flow", EmitMode::Jsonl)
        .expect("run capture remains available after path replacement");

    assert_eq!(
        output.stdout,
        fs::read_to_string(&accepted_path).expect("writer-accepted run stream readable")
    );
    assert_eq!(
        fs::read_to_string(&output.session_path).expect("replacement run path readable"),
        replacement
    );
}

#[test]
fn corrupted_session_log_is_rejected_without_rewrite() {
    let workspace = workspace_copy("smoke-flow");
    let session_dir = crate::tests::helpers::ensure_workspace_session_dir(&workspace);
    let path = session_dir.join("bad001.jsonl");
    fs::write(&path, "{\"not\":\"an event\"}\n").expect("corrupt log written");
    let before = fs::read_to_string(&path).expect("corrupt log readable");

    let mut reader = SessionEventReader::open(&workspace, "bad001").expect("reader opens");
    assert!(reader.read_after(0).is_err());
    assert_eq!(
        fs::read_to_string(&path).expect("corrupt log remains readable"),
        before
    );
}

#[test]
fn appended_session_log_validator_rejects_each_boundary_violation() {
    let started = base_event().canonical_jsonl().expect("started serializes");
    let completed = session_event_line("meta001", "evt-002", EventType::SessionCompleted, 2);
    let cases = [
        (
            "session change",
            started.clone(),
            session_event_line("other001", "evt-002", EventType::SessionCompleted, 2),
            "one session_id",
        ),
        (
            "duplicate event id",
            started.clone(),
            session_event_line("meta001", "evt-001", EventType::SessionCompleted, 2),
            "unique event_id",
        ),
        (
            "event after terminal session",
            format!("{started}{completed}"),
            event_line(
                "evt-003",
                EventType::SessionResumed,
                "meta001",
                3,
                None,
                serde_json::json!({"reason":"late"}),
            ),
            "after terminal session event",
        ),
        (
            "duplicate flow id",
            format!("{started}{}", flow_started_line("evt-002", 2)),
            event_line(
                "evt-003",
                EventType::FlowStarted,
                "meta001",
                3,
                Some("flow-001"),
                serde_json::json!({"flow_definition_id":"other-flow"}),
            ),
            "unique flow_id",
        ),
    ];
    for (name, prior, appended, expected) in cases {
        let prior_events = validate_session_log_text(Path::new("append.jsonl"), "meta001", &prior)
            .expect("prior events validate");
        let Err(err) = validate_appended_session_log_text(
            Path::new("append.jsonl"),
            "meta001",
            &prior_events,
            &appended,
        ) else {
            panic!("{name} must be rejected");
        };
        assert!(
            matches!(err, RuntimeError::Protocol(ref message) if message.contains(expected)),
            "{name}: {err}"
        );
    }
}
