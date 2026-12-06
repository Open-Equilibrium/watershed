use super::super::load::parse_registry_block;
use super::super::model::{FlowValue, PhaseSubflow, RegistryBlock, ScriptRuntime, SubflowStart};
use super::super::parser::{MAX_YAML_BYTES, parse_safe_yaml_config};
use super::super::paths::{is_valid_block_id, is_valid_command_id};
use proptest::prelude::*;

proptest! {
    #[test]
    fn parser_never_panics_on_arbitrary_utf8(
        source in prop::collection::vec(any::<char>(), 0..1024)
            .prop_map(|chars| chars.into_iter().collect::<String>())
    ) {
        let _ = parse_registry_block("property.yaml", &source);
    }
}

#[test]
fn parser_preserves_quoted_merge_key_as_literal_map_key() {
    let value: FlowValue = parse_safe_yaml_config(
        "quoted-merge-key.yaml",
        "type: map\nvalue:\n  \"<<\":\n    type: string\n    value: literal\n",
    )
    .expect("a quoted merge-key spelling is a literal YAML string key");

    let FlowValue::Map(fields) = value else {
        panic!("expected a map flow value");
    };
    assert_eq!(fields.get("<<"), Some(&FlowValue::String("literal".into())));
}

#[test]
fn parser_enforces_registry_schema() {
    let tool =
        include_str!("../../../../flow-agent/fixtures/hello-flow/registry/tools/read-file.yaml");
    let instruction = include_str!(
        "../../../../flow-agent/fixtures/hello-flow/registry/instructions/inspect-input.yaml"
    );
    let phase =
        include_str!("../../../../flow-agent/fixtures/hello-flow/registry/phases/inspect.yaml");
    let flow_block =
        include_str!("../../../../flow-agent/fixtures/hello-flow/registry/flows/hello-flow.yaml");
    for (case, source) in [
        tool.replacen("id: read-file", "id: ReadFile", 1),
        tool.replace("command_id: agent-read", "command_id: AgentRead"),
        tool.replace("name: \"--file\"", "name: file"),
        tool.replace(
            "      max_length: 128\n",
            "      max_length: 128\n    - name: \"--file\"\n      value_type: none\n      required: false\n",
        ),
        tool.replace("value_type: workspace-relative-path", "value_type: string")
            .replace("      max_length: 128\n", ""),
        instruction.replace(
            "prompt: \"Read the selected input and report only deterministic facts.\"",
            "prompt: \"\"",
        ),
        phase.replace("  output:\n    type: string\n", ""),
        flow_block.replace("phase_refs: [inspect, summarize]", "phase_refs: []"),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(
            parse_registry_block("invalid.yaml", &source).is_err(),
            "case {case}"
        );
    }
}

#[test]
fn parser_enforces_the_document_budget() {
    const PREFIX: &str = "instruction:\n  id: inspect\n  name: Inspect\n  prompt: ";
    let definition = format!("{PREFIX}Inspect\n");
    let at_limit = format!(
        "{definition}#{}\n",
        "x".repeat(MAX_YAML_BYTES - definition.len() - 2)
    );
    assert_eq!(at_limit.len(), MAX_YAML_BYTES);
    assert!(parse_registry_block("at-limit.yaml", &at_limit).is_ok());

    parse_registry_block("oversized.yaml", &format!("{at_limit} "))
        .expect_err("one additional byte exceeds the document budget");
}

#[test]
fn parser_handles_block_script_bodies_and_requires_content() {
    let fixture = include_str!(
        "../../../../flow-agent/fixtures/hello-flow/registry/tools/write-summary.yaml"
    );
    let literal = fixture.replace(
        "    printf '%s\\n' \"$SUMMARY\" > out/summary.txt\n",
        "    #!/bin/sh\n    write_scope: [\"literal-only\"]\n    ---\n    printf '%s\\n' \"$SUMMARY\" > out/summary.txt\n",
    );
    let block = parse_registry_block("literal-script-body.yaml", &literal)
        .expect("literal script source is opaque to registry parsing");

    let RegistryBlock::Tool(tool) = block else {
        panic!("expected tool block");
    };
    assert_eq!(tool.script_runtime, Some(ScriptRuntime::PosixSh));
    assert_eq!(
        tool.script_body.as_deref(),
        Some(
            "#!/bin/sh\nwrite_scope: [\"literal-only\"]\n---\nprintf '%s\\n' \"$SUMMARY\" > out/summary.txt\n"
        )
    );

    let duplicate = literal.replacen(
        "  script_runtime: posix-sh\n",
        "  script_runtime: posix-sh\n  script_runtime: posix-sh\n",
        1,
    );
    parse_registry_block("real-duplicate.yaml", &duplicate)
        .expect_err("a real sibling field remains a duplicate");

    let body = "  script_body: |\n    printf '%s\\n' \"$SUMMARY\" > out/summary.txt\n";
    for (name, source) in [
        ("missing-script-body.yaml", fixture.replace(body, "")),
        (
            "empty-script-body.yaml",
            fixture.replace(body, "  script_body: \"\"\n"),
        ),
    ] {
        assert!(parse_registry_block(name, &source).is_err(), "{name}");
    }

    let folded = fixture.replacen("  script_body: |", "  script_body: >", 1);
    parse_registry_block("folded-script-body.yaml", &folded)
        .expect("standard folded YAML scalars are accepted");
}

#[test]
fn parser_accepts_standard_yaml_layout_and_quoted_tabs() {
    for (name, source, expected_prompt) in [
        (
            "quoted-tab.yaml",
            "instruction:\n  id: quoted-tab\n  name: QuotedTab\n  prompt: \"left\tright\"\n",
            "left\tright",
        ),
        (
            "three-space-indent.yaml",
            "instruction:\n   id: three-space-indent\n   name: ThreeSpaceIndent\n   prompt: Inspect\n",
            "Inspect",
        ),
    ] {
        let RegistryBlock::Instruction(instruction) =
            parse_registry_block(name, source).expect("valid YAML 1.2 parses")
        else {
            panic!("expected instruction block");
        };
        assert_eq!(instruction.prompt, expected_prompt);
    }
}

#[test]
fn parser_rejects_malformed_or_quoted_typed_scalars() {
    let parameter_tool =
        include_str!("../../../../flow-agent/fixtures/hello-flow/registry/tools/read-file.yaml");
    let integer_parameter = parameter_tool.replace(
        "      value_type: workspace-relative-path\n      required: true\n      value_pattern: \"^[A-Za-z0-9_./-]+$\"\n      max_length: 128",
        "      value_type: integer\n      required: true\n      min: nope",
    );

    for (case, source) in [
        parameter_tool.replace("required: true", "required: \"true\""),
        parameter_tool.replace("required: true", "required: True"),
        parameter_tool.replace("max_length: 128", "max_length: \"128\""),
        integer_parameter.replace("min: nope", "min: \"1\""),
        integer_parameter,
    ]
    .into_iter()
    .enumerate()
    {
        assert!(
            parse_registry_block("typed-scalar.yaml", &source).is_err(),
            "schema-typed scalar case {case} must use its declared representation"
        );
    }
}

#[test]
fn ids_follow_v0_token_rules() {
    for value in ["hello-flow", "read_file_1", "com0", "com10"] {
        assert!(is_valid_block_id(value), "{value}");
    }
    for value in ["", "HelloFlow", "../hello", "nul", "com1", "lpt9"] {
        assert!(!is_valid_block_id(value), "{value}");
    }

    assert!(is_valid_command_id("agent-read"));
    assert!(!is_valid_command_id("1-agent-read"));
    assert!(!is_valid_command_id("agent.read"));
}

#[test]
fn a_phase_declares_subflows_started_by_its_llm_or_per_list_item() {
    let block = parse_registry_block(
        "explore.yaml",
        "phase: {id: explore, name: Explore, instruction_refs: [], tool_refs: [], subflows: [{flow: scraper, start: llm, continue_on_error: true}, {flow: fact-check, start: {each: claims}}], output: {type: string}}",
    )
    .expect("a Phase with subflows parses");

    let RegistryBlock::Phase(phase) = block else {
        panic!("expected phase block");
    };
    assert_eq!(
        phase.subflows,
        [
            PhaseSubflow {
                flow: "scraper".to_owned(),
                start: SubflowStart::Llm,
                continue_on_error: true,
            },
            PhaseSubflow {
                flow: "fact-check".to_owned(),
                start: SubflowStart::Each("claims".to_owned()),
                continue_on_error: false,
            },
        ]
    );
}
