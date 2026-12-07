use crate::{
    runtime::{
        session::run_flow,
        session_reading::SessionEventReader,
        types::{EmitMode, RuntimeError},
    },
    tests::{
        helpers::replace_registry_text,
        test_support::{session_home_path, workspace_copy},
    },
};
use proto::EventType;
use std::{fs, path::Path};

fn exceed_context_budget_with_valid_instructions(workspace: &Path) {
    const PROMPT_BYTES: usize = core_script::MAX_REGISTRY_DEFINITION_BYTES - 4 * 1024;
    let instructions = [
        ("context-load-a", "ContextLoadA"),
        ("context-load-b", "ContextLoadB"),
    ];
    for (id, name) in instructions {
        let definition = format!(
            "instruction:\n  id: {id}\n  name: {name}\n  prompt: \"{}\"\n",
            "x".repeat(PROMPT_BYTES)
        );
        for registry in [
            workspace.join("registry"),
            session_home_path().join("registry"),
        ] {
            fs::write(
                registry.join("instructions").join(format!("{id}.yaml")),
                &definition,
            )
            .expect("valid large instruction writes");
        }
    }
    replace_registry_text(
        workspace,
        "phases/inspect.yaml",
        "instruction_refs: [inspect-input]",
        "instruction_refs: [context-load-a, context-load-b]",
    );
}

#[test]
fn persisted_terminal_error_identifies_its_session_and_typed_cause() {
    let workspace = workspace_copy("hello-flow");
    exceed_context_budget_with_valid_instructions(&workspace);

    let err = run_flow(&workspace, "hello-flow", EmitMode::Human)
        .expect_err("the committed context failure must be returned");
    let RuntimeError::SessionFailed { session_id, source } = &err else {
        panic!("expected identified session failure, got {err:?}");
    };
    assert_eq!(session_id, "hello-flow");
    let RuntimeError::ContextBudgetExceeded {
        input_budget_tokens,
        required_bytes,
    } = source.as_ref()
    else {
        panic!("expected typed context budget cause, got {source:?}");
    };
    assert!(
        err.to_string()
            .starts_with("session hello-flow failed: context_budget_exceeded:"),
        "{err}"
    );
    let mut reader =
        SessionEventReader::open(&workspace, "hello-flow").expect("failed session reader opens");
    let events = reader
        .read_after(0)
        .expect("failed session log remains authoritative");
    let error = events
        .iter()
        .find(|event| event.event_type == EventType::Error)
        .expect("persisted failure includes an error event");
    assert_eq!(error.payload["code"], "context_budget_exceeded");
    assert_eq!(
        error.payload["data"],
        serde_json::json!({
            "input_budget_tokens": input_budget_tokens,
            "required_bytes": required_bytes,
        })
    );
    assert_eq!(
        events.last().map(|event| &event.event_type),
        Some(&EventType::SessionFailed)
    );
}
