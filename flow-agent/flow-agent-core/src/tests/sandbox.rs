use super::test_support::workspace_copy;
use crate::runtime::{failures::negative_reason_for_tool, types::RuntimeError};

#[test]
fn negative_command_grammar_rejects_extra_and_unknown_operations() {
    let workspace = workspace_copy("negative");
    let registry = super::helpers::load_test_registry(&workspace, "negative-write");
    let mut extra_arg_tool = registry
        .tool_block("negative-tool")
        .expect("negative tool exists")
        .clone();
    extra_arg_tool.command = core_script::ToolCommand::Predefined {
        command_id: "agent-negative".to_owned(),
        argv: vec!["write".to_owned(), "network".to_owned()],
    };
    assert!(matches!(
        negative_reason_for_tool(&extra_arg_tool),
        Err(RuntimeError::Protocol(message)) if message.contains("one denied operation")
    ));

    let mut unsupported_operation_tool = extra_arg_tool;
    unsupported_operation_tool.command = core_script::ToolCommand::Predefined {
        command_id: "agent-negative".to_owned(),
        argv: vec!["process".to_owned()],
    };
    assert!(matches!(
        negative_reason_for_tool(&unsupported_operation_tool),
        Err(RuntimeError::Protocol(message)) if message.contains("unsupported negative")
    ));
}
