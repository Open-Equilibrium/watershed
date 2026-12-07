use super::super::error::SemanticValidationError;
use super::super::model::{
    AllowedParameter, BlockIdentity, ParameterValueType, ToolBlock, ToolCommand, ToolKind,
};
use super::super::semantics::validate_tool_semantics;
use super::super::values::parameter_pattern_matches;
use super::own_script_tool;

fn parameter(name: &str, value_type: ParameterValueType) -> AllowedParameter {
    AllowedParameter {
        name: name.to_owned(),
        value_type,
        required: true,
        allowed_values: Vec::new(),
        value_pattern: None,
        max_length: None,
        min: None,
        max: None,
    }
}

fn label_parameter(value_pattern: &str) -> AllowedParameter {
    AllowedParameter {
        value_pattern: Some(value_pattern.to_owned()),
        max_length: Some(32),
        ..parameter("--label", ParameterValueType::String)
    }
}

fn predefined_tool(argv: Vec<String>, script_body: Option<String>) -> ToolBlock {
    ToolBlock {
        allowed_parameters: Vec::new(),
        command: ToolCommand::Predefined {
            command_id: "agent-echo".to_owned(),
            argv,
        },
        identity: BlockIdentity {
            id: "echo".to_owned(),
            name: "Echo".to_owned(),
        },
        script_body,
        script_runtime: None,
        tool_kind: ToolKind::PredefinedCommand,
    }
}

#[test]
fn semantic_validation_requires_own_script_command_to_match_tool_id() {
    let mut tool = own_script_tool("write-summary", "script:other-tool");

    let err = validate_tool_semantics(&tool).expect_err("mismatched script id rejected");

    assert_eq!(
        err,
        SemanticValidationError::OwnScriptCommandIdMismatch {
            command: "script:other-tool".to_owned(),
            tool_id: "write-summary".to_owned(),
        }
    );

    tool.command = ToolCommand::OwnScript("script:write-summary".to_owned());
    validate_tool_semantics(&tool).expect("matching script id accepted");
}

#[test]
fn semantic_validation_rejects_invalid_tool_execution_fields() {
    validate_tool_semantics(&predefined_tool(Vec::new(), None))
        .expect("a predefined tool without script fields is valid");
    let script = |edit: fn(&mut ToolBlock)| {
        let mut tool = own_script_tool("write-summary", "script:write-summary");
        edit(&mut tool);
        tool
    };
    let mut nul_enum = parameter("--mode", ParameterValueType::Enum);
    nul_enum.allowed_values = vec!["unsafe\0value".to_owned()];
    let mut nul_enum_tool = own_script_tool("parameterized", "script:parameterized");
    nul_enum_tool.allowed_parameters.push(nul_enum);
    let mut kind_mismatch = predefined_tool(Vec::new(), Some("echo unexpected".to_owned()));
    kind_mismatch.tool_kind = ToolKind::OwnScript;

    for (case, tool) in [
        script(|tool| tool.script_runtime = None),
        script(|tool| tool.script_body = None),
        script(|tool| tool.script_body = Some("   \n".to_owned())),
        script(|tool| tool.script_body = Some("printf '\0'".to_owned())),
        nul_enum_tool,
        predefined_tool(Vec::new(), Some("echo unexpected".to_owned())),
        predefined_tool(vec!["unsafe\0argument".to_owned()], None),
        kind_mismatch,
    ]
    .into_iter()
    .enumerate()
    {
        assert!(validate_tool_semantics(&tool).is_err(), "case {case}");
    }
}

#[test]
fn semantic_validation_compiles_finite_anchored_parameter_patterns() {
    let mut tool = own_script_tool("pattern-tool", "script:pattern-tool");
    tool.allowed_parameters.push(label_parameter("[a-z]+"));
    validate_tool_semantics(&tool).expect("finite regular expression is accepted");
    assert!(parameter_pattern_matches("safe|evil", "evil").expect("ordinary pattern"));
    assert!(!parameter_pattern_matches("safe|evil", "prefixevil").expect("valid alternation"));

    for pattern in [
        r"safe)\z|(?:evil",
        "(?=unsupported)",
        "(?x)safe # c",
        "(?ix:safe)",
    ] {
        assert!(
            parameter_pattern_matches(pattern, "safe").is_err(),
            "{pattern}"
        );
        tool.allowed_parameters[0] = label_parameter(pattern);
        assert!(validate_tool_semantics(&tool).is_err(), "{pattern}");
    }

    let mut count = parameter("--count", ParameterValueType::Integer);
    count.min = Some(2);
    count.max = Some(1);
    tool.allowed_parameters[0] = count;
    assert!(
        validate_tool_semantics(&tool).is_err(),
        "integer bounds must be ordered"
    );
}
