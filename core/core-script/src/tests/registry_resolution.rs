use super::super::error::{RegistryError, SemanticValidationError};
use super::super::load::{
    parse_registry_block, validate_registry_from_root, validate_registry_from_root_dir,
};
use super::super::model::{
    AllowedParameter, BlockIdentity, FlowBlock, FlowValue, InstructionBlock, InstructionParameter,
    MAX_BLOCK_NAME_CHARS, MAX_FLOW_FANOUT, MAX_FLOW_NESTING_DEPTH, MAX_PHASE_FANOUT,
    MAX_PHASE_NESTING_DEPTH, ParameterValueType, PhaseBlock, PhaseLoop, PhaseTransition,
    RegistryBlock, ResolvedRegistry, SubflowStart, ToolBlock, ToolCommand, ToolKind, ValueContract,
    ValueFieldContract, ValuePathSegment, ValuePredicate,
};
use super::{
    flow_chain_blocks, own_script_tool, phase_chain_block, phase_chain_blocks, registry_location,
    simple_phase_block, starting_phase, temp_registry_dir, test_phase,
};
use std::collections::BTreeMap;

fn identity(id: &str, name: &str) -> BlockIdentity {
    BlockIdentity {
        id: id.to_owned(),
        name: name.to_owned(),
    }
}

fn instruction(id: &str, name: &str, prompt: &str) -> RegistryBlock {
    RegistryBlock::Instruction(InstructionBlock {
        identity: identity(id, name),
        prompt: prompt.to_owned(),
        parameters: Vec::new(),
    })
}

fn flow(id: &str, name: &str, phase: &str) -> RegistryBlock {
    RegistryBlock::Flow(FlowBlock {
        identity: identity(id, name),
        phase_refs: vec![phase.to_owned()],
        transitions: Vec::new(),
    })
}

fn transition(from: &str, to: &str, equals: FlowValue) -> PhaseTransition {
    PhaseTransition {
        from_phase_ref: from.to_owned(),
        to_phase_ref: to.to_owned(),
        when: ValuePredicate {
            path: Vec::new(),
            equals,
        },
    }
}

fn value_field(name: &str, value_contract: ValueContract) -> ValueFieldContract {
    ValueFieldContract {
        name: name.to_owned(),
        required: true,
        value_contract,
    }
}

#[test]
fn phase_transitions_reject_non_forward_references() {
    let error = ResolvedRegistry::from_blocks([
        simple_phase_block("draft"),
        simple_phase_block("review"),
        RegistryBlock::Phase(PhaseBlock {
            identity: identity("delivery", "Delivery"),
            phase_refs: vec!["draft".to_owned(), "review".to_owned()],
            result_from: Some("review".to_owned()),
            transitions: vec![transition("review", "draft", FlowValue::Boolean(true))],
            ..test_phase()
        }),
    ])
    .expect_err("backward transitions are rejected");

    assert!(matches!(error, RegistryError::InvalidTransition { .. }));
}

#[test]
fn registry_bounds_flow_graphs() {
    let cycle = ResolvedRegistry::from_blocks([
        RegistryBlock::Phase(starting_phase("start-b", vec!["b".to_owned()])),
        RegistryBlock::Phase(starting_phase("start-a", vec!["a".to_owned()])),
        flow("a", "A", "start-b"),
        flow("b", "B", "start-a"),
    ]);
    assert!(matches!(cycle, Err(RegistryError::FlowCycle { .. })));

    assert_eq!(MAX_FLOW_NESTING_DEPTH, 16);
    ResolvedRegistry::from_blocks(flow_chain_blocks(MAX_FLOW_NESTING_DEPTH, 1))
        .expect("max flow nesting depth is accepted");
    assert!(matches!(
        ResolvedRegistry::from_blocks(flow_chain_blocks(MAX_FLOW_NESTING_DEPTH + 1, 1)),
        Err(RegistryError::FlowDepthExceeded { flow_id, depth, max })
            if flow_id == format!("flow-{MAX_FLOW_NESTING_DEPTH:03}")
                && depth == MAX_FLOW_NESTING_DEPTH + 1
                && max == MAX_FLOW_NESTING_DEPTH
    ));

    let mut shared_tail = flow_chain_blocks(MAX_FLOW_NESTING_DEPTH, 1);
    shared_tail.push(RegistryBlock::Phase(starting_phase(
        "zz-parent-phase",
        vec!["flow-000".to_owned()],
    )));
    shared_tail.push(flow("zz-parent", "Parent", "zz-parent-phase"));
    assert!(matches!(
        ResolvedRegistry::from_blocks(shared_tail),
        Err(RegistryError::FlowDepthExceeded { depth, max, .. })
            if depth == MAX_FLOW_NESTING_DEPTH + 1 && max == MAX_FLOW_NESTING_DEPTH
    ));
    ResolvedRegistry::from_blocks(flow_chain_blocks(MAX_FLOW_NESTING_DEPTH, 2))
        .expect("duplicated acyclic subflow tail validates");

    let fanout = |count| {
        let mut blocks = flow_chain_blocks(2, 1);
        blocks[0] = RegistryBlock::Phase(starting_phase(
            "chain-phase-000",
            vec!["flow-001".to_owned(); count],
        ));
        ResolvedRegistry::from_blocks(blocks)
    };
    fanout(MAX_FLOW_FANOUT).expect("32 subflows are accepted");
    assert!(matches!(
        fanout(MAX_FLOW_FANOUT + 1),
        Err(RegistryError::SubflowFanoutExceeded { count, max, .. })
            if count == MAX_FLOW_FANOUT + 1 && max == MAX_FLOW_FANOUT
    ));
}

#[test]
fn a_phase_starts_subflows_under_free_function_names_or_named_fields() {
    let refused = |phase: PhaseBlock, flow: &str, tool: Option<ToolBlock>| {
        let mut blocks = flow_chain_blocks(2, 1);
        blocks[0] = RegistryBlock::Phase(phase);
        if let RegistryBlock::Flow(child) = &mut blocks[3] {
            child.identity.id = flow.to_owned();
        }
        blocks.extend(tool.map(RegistryBlock::Tool));
        ResolvedRegistry::from_blocks(blocks)
            .expect_err("the provider would see an ambiguous or invalid function name")
            .to_string()
    };
    let llm = |phase: &mut PhaseBlock| {
        for subflow in &mut phase.subflows {
            subflow.start = SubflowStart::Llm;
        }
    };

    let mut twice = starting_phase(
        "chain-phase-000",
        vec!["flow-001".to_owned(), "Flow 001".to_owned()],
    );
    llm(&mut twice);
    assert!(refused(twice, "flow-001", None).contains("more than once"));

    let mut shadowed = starting_phase("chain-phase-000", vec!["Flow 001".to_owned()]);
    llm(&mut shadowed);
    shadowed.tool_refs = vec!["TestTool".to_owned()];
    let tool = own_script_tool("subflow-flow-001", "script:subflow-flow-001");
    assert!(refused(shadowed, "flow-001", Some(tool)).contains("Tool"));

    let long = "f".repeat(57);
    let mut too_long = starting_phase("chain-phase-000", vec![long.clone()]);
    llm(&mut too_long);
    assert!(refused(too_long, &long, None).contains("64"));

    let mut unnamed = starting_phase("chain-phase-000", vec!["flow-001".to_owned()]);
    unnamed.subflows[0].start = SubflowStart::Each(String::new());
    assert!(refused(unnamed, "flow-001", None).contains("field name"));
}

#[test]
fn registry_rejects_duplicate_and_ambiguous_identities() {
    let resolve = |first: (&str, &str), second: (&str, &str)| {
        ResolvedRegistry::from_blocks([
            instruction(first.0, first.1, "first"),
            instruction(second.0, second.1, "second"),
        ])
        .expect_err("conflicting identities are rejected")
    };

    assert!(matches!(
        resolve(("alpha", "Alpha"), ("beta", "alpha")),
        RegistryError::AmbiguousReference { kind: "instruction", reference } if reference == "alpha"
    ));
    assert!(matches!(
        resolve(("same", "First"), ("same", "Second")),
        RegistryError::DuplicateId { kind: "instruction", id } if id == "same"
    ));
    assert!(matches!(
        resolve(("first", "alias"), ("alias", "Second")),
        RegistryError::AmbiguousReference { kind: "instruction", reference } if reference == "alias"
    ));
    assert!(matches!(
        resolve(("composed", "Café"), ("decomposed", "Cafe\u{301}")),
        RegistryError::DuplicateName { kind: "instruction", name } if name == "Café"
    ));
}

#[test]
fn registry_refuses_non_nfc_definition_text_instead_of_converting_it() {
    let decomposed = "Cafe\u{301}";
    let predefined = |argv: Vec<String>, allowed_values: Vec<String>| {
        RegistryBlock::Tool(ToolBlock {
            allowed_parameters: vec![AllowedParameter {
                name: "--mode".to_owned(),
                value_type: ParameterValueType::Enum,
                required: false,
                allowed_values,
                value_pattern: None,
                max_length: None,
                min: None,
                max: None,
            }],
            command: ToolCommand::Predefined {
                command_id: "agent-echo".to_owned(),
                argv,
            },
            identity: identity("echo", "Echo"),
            script_body: None,
            script_runtime: None,
            tool_kind: ToolKind::PredefinedCommand,
        })
    };
    let predicate_under = |key: &str| {
        let mut phase = test_phase();
        phase.output = ValueContract::Map {
            fields: vec![value_field(
                "choice",
                ValueContract::Map {
                    fields: vec![value_field(key, ValueContract::String { max_length: None })],
                },
            )],
        };
        phase.loop_config = Some(PhaseLoop {
            max_iterations: 2,
            until: ValuePredicate {
                path: vec![ValuePathSegment::Field {
                    field: "choice".to_owned(),
                }],
                equals: FlowValue::Map(BTreeMap::from([(
                    key.to_owned(),
                    FlowValue::String(decomposed.to_owned()),
                )])),
            },
        });
        RegistryBlock::Phase(phase)
    };
    let mut body = own_script_tool("decomposed-body", "script:decomposed-body");
    body.script_body = Some(format!("printf '{decomposed}\\n'"));

    for block in [
        RegistryBlock::Tool(body),
        predefined(vec![decomposed.to_owned()], Vec::new()),
        predefined(Vec::new(), vec![decomposed.to_owned()]),
        instruction("prompt", "Prompt", decomposed),
        predicate_under("target_ref"),
        predicate_under("result_from"),
    ] {
        let error = ResolvedRegistry::from_blocks([block])
            .expect_err("non-NFC definition text is refused, not converted");
        assert!(
            matches!(error, RegistryError::NonNfcDefinitionText { .. }),
            "{error}"
        );
    }
}

#[test]
fn resolved_registry_canonicalizes_names_and_declaration_order() {
    let parameter = |name: &str, value_type, allowed_values: Vec<String>| AllowedParameter {
        name: name.to_owned(),
        value_type,
        required: false,
        allowed_values,
        value_pattern: None,
        max_length: None,
        min: None,
        max: None,
    };
    let mut tool = own_script_tool("canonical-tool", "script:canonical-tool");
    tool.identity.name = "Cafe\u{301}Tool".to_owned();
    tool.allowed_parameters = vec![
        parameter(
            "--z-last",
            ParameterValueType::Enum,
            vec!["zeta".to_owned(), "alpha".to_owned()],
        ),
        parameter("--a-first", ParameterValueType::None, Vec::new()),
    ];
    let boolean = |name: &str| value_field(name, ValueContract::Boolean {});
    let mut phase = test_phase();
    phase.output = ValueContract::Map {
        fields: vec![
            boolean("zeta"),
            value_field(
                "alpha",
                ValueContract::Map {
                    fields: vec![boolean("nested-zeta"), boolean("nested-alpha")],
                },
            ),
        ],
    };
    let review = InstructionBlock {
        identity: identity("review", "Review"),
        prompt: "{{zeta}} {{alpha}}".to_owned(),
        parameters: ["zeta", "alpha"]
            .map(|name| InstructionParameter {
                name: name.to_owned(),
                value_contract: ValueContract::Boolean {},
            })
            .to_vec(),
    };

    let registry = ResolvedRegistry::from_blocks([
        RegistryBlock::Tool(tool),
        RegistryBlock::Phase(phase),
        RegistryBlock::Instruction(review),
    ])
    .expect("canonical blocks resolve");
    let tool = registry
        .tool_block("canonical-tool")
        .expect("canonical tool remains available");
    let phase = serde_json::to_value(registry.phase_block("phase").expect("phase remains"))
        .expect("Phase serializes");

    assert_eq!(tool.identity.name, "CaféTool");
    assert_eq!(
        tool.allowed_parameters
            .iter()
            .map(|parameter| parameter.name.as_str())
            .collect::<Vec<_>>(),
        ["--a-first", "--z-last"]
    );
    assert_eq!(tool.allowed_parameters[1].allowed_values, ["alpha", "zeta"]);
    assert_eq!(phase["output"]["fields"][0]["name"], "alpha");
    assert_eq!(
        phase["output"]["fields"][0]["value_contract"]["fields"][0]["name"],
        "nested-alpha"
    );
    assert_eq!(
        registry
            .instruction_block("review")
            .expect("instruction remains")
            .parameters[0]
            .name,
        "alpha"
    );
}

#[test]
fn canonicalized_block_names_obey_the_character_limit() {
    let expanding = |count| instruction("expanded", &"\u{0344}".repeat(count), "Inspect");
    let at_limit = ResolvedRegistry::from_blocks([expanding(MAX_BLOCK_NAME_CHARS / 2)])
        .expect("canonical name at the character limit is accepted");
    assert_eq!(
        at_limit
            .instruction_block("expanded")
            .expect("instruction remains available")
            .identity
            .name
            .chars()
            .count(),
        MAX_BLOCK_NAME_CHARS
    );

    ResolvedRegistry::from_blocks([expanding(MAX_BLOCK_NAME_CHARS)])
        .expect_err("canonical name above the character limit is rejected");
}

#[test]
fn registry_rejects_programmatic_invalid_shapes() {
    let resolve = |id: &str, name: &str, prompt: &str| {
        ResolvedRegistry::from_blocks([instruction(id, name, prompt)])
            .expect_err("programmatic blocks pass the same shape checks as parsed blocks")
    };

    assert!(matches!(
        resolve("../bad", "Bad", "Inspect"),
        RegistryError::InvalidBlockId(id) if id == "../bad"
    ));
    assert!(matches!(
        resolve("empty-name", "", "Inspect"),
        RegistryError::InvalidBlockName { kind: "instruction", id } if id == "empty-name"
    ));
    assert!(matches!(
        resolve("empty-prompt", "EmptyPrompt", ""),
        RegistryError::Parse { .. }
    ));
}

#[test]
fn public_registry_validation_checks_path_and_capability_entry_points() {
    let root = temp_registry_dir("public-validation");
    std::fs::write(
        root.join("instruction.yaml"),
        "instruction:\n  id: inspect\n  name: Inspect\n  prompt: Inspect\n",
    )
    .expect("registry definition written");
    let (workspace, registry_root) = registry_location(&root);

    validate_registry_from_root(workspace, registry_root)
        .expect("path-based registry validation succeeds");
    let workspace_dir = cap_std::fs::Dir::open_ambient_dir(workspace, cap_std::ambient_authority())
        .expect("workspace capability opens");
    validate_registry_from_root_dir(&workspace_dir, workspace, registry_root)
        .expect("capability-based registry validation succeeds");
}

#[test]
fn registry_resolves_normalized_name_references() {
    let registry = ResolvedRegistry::from_blocks([
        instruction("inspect", "Café", "Inspect"),
        RegistryBlock::Phase(PhaseBlock {
            identity: identity("phase", "Phase"),
            instruction_refs: vec!["Cafe\u{301}".to_owned()],
            ..test_phase()
        }),
    ])
    .expect("canonically equivalent name reference resolves");

    assert_eq!(
        registry
            .instruction_block("Cafe\u{301}")
            .expect("decomposed reference resolves")
            .identity
            .id,
        "inspect"
    );
}

#[test]
fn registry_rejects_duplicate_phase_references() {
    for (phase, kind, id) in [
        (
            PhaseBlock {
                phase_refs: vec!["attempt".to_owned(); 2],
                result_from: Some("attempt".to_owned()),
                ..test_phase()
            },
            "child phase reference",
            "phase.attempt",
        ),
        (
            PhaseBlock {
                tool_refs: vec!["echo".to_owned(); 2],
                ..test_phase()
            },
            "phase tool reference",
            "phase.echo",
        ),
        (
            PhaseBlock {
                instruction_refs: vec!["inspect".to_owned(); 2],
                ..test_phase()
            },
            "phase instruction reference",
            "phase.inspect",
        ),
    ] {
        let error = ResolvedRegistry::from_blocks([
            simple_phase_block("attempt"),
            RegistryBlock::Tool(own_script_tool("echo", "script:echo")),
            instruction("inspect", "Inspect", "Inspect"),
            RegistryBlock::Phase(phase),
        ])
        .expect_err("duplicate Phase references must fail");
        assert!(
            matches!(
                &error,
                RegistryError::DuplicateId { kind: actual_kind, id: actual_id }
                    if *actual_kind == kind && actual_id == id
            ),
            "{error}"
        );
    }
}

#[test]
fn composite_phase_references_stay_within_its_direct_children() {
    let parent = |phase_refs: Vec<&str>, result_from: &str, transitions| {
        RegistryBlock::Phase(PhaseBlock {
            identity: identity("parent", "Parent"),
            phase_refs: phase_refs.into_iter().map(str::to_owned).collect(),
            result_from: Some(result_from.to_owned()),
            transitions,
            ..test_phase()
        })
    };
    let resolve = |parent: RegistryBlock| {
        ResolvedRegistry::from_blocks([
            simple_phase_block("source"),
            simple_phase_block("target"),
            simple_phase_block("outside"),
            parent,
        ])
        .expect_err("composite references must stay within its direct children")
    };
    let go = || FlowValue::String("continue".to_owned());

    for (phase, expected_kind) in [
        (
            parent(vec!["source"], "outside", Vec::new()),
            "direct child Phase result",
        ),
        (
            parent(
                vec!["target"],
                "target",
                vec![transition("outside", "target", go())],
            ),
            "Transition source child Phase",
        ),
        (
            parent(
                vec!["source"],
                "source",
                vec![transition("source", "outside", go())],
            ),
            "Transition target child Phase",
        ),
    ] {
        assert!(matches!(
            resolve(phase),
            RegistryError::MissingReference { reference_kind, reference, .. }
                if reference_kind == expected_kind && reference == "outside"
        ));
    }

    let mismatched_predicate = parent(
        vec!["source", "target"],
        "target",
        vec![transition("source", "target", FlowValue::Boolean(true))],
    );
    assert!(matches!(
        resolve(mismatched_predicate),
        RegistryError::Semantic(SemanticValidationError::InvalidPhaseDefinition {
            phase_id,
            ..
        }) if phase_id == "parent"
    ));
}

#[test]
fn registry_bounds_recursive_phase_graphs() {
    assert_eq!(MAX_PHASE_NESTING_DEPTH, 16);
    ResolvedRegistry::from_blocks(phase_chain_blocks(MAX_PHASE_NESTING_DEPTH))
        .expect("the maximum Phase nesting depth is accepted");

    let error = ResolvedRegistry::from_blocks(phase_chain_blocks(MAX_PHASE_NESTING_DEPTH + 1))
        .expect_err("Phase nesting beyond the maximum must fail");
    assert!(matches!(
        error,
        RegistryError::PhaseDepthExceeded { depth, max, .. }
            if depth == MAX_PHASE_NESTING_DEPTH + 1 && max == MAX_PHASE_NESTING_DEPTH
    ));

    let mut first = phase_chain_block(0, 2);
    first.phase_refs = vec!["phase-001".to_owned()];
    first.result_from = Some("phase-001".to_owned());
    let mut second = phase_chain_block(1, 2);
    second.phase_refs = vec!["phase-000".to_owned()];
    second.result_from = Some("phase-000".to_owned());
    let error =
        ResolvedRegistry::from_blocks([RegistryBlock::Phase(first), RegistryBlock::Phase(second)])
            .expect_err("recursive Phase cycles must fail");
    assert!(matches!(error, RegistryError::PhaseCycle { .. }));

    let mut blocks = (0..=MAX_PHASE_FANOUT)
        .map(|index| simple_phase_block(&format!("child-{index:03}")))
        .collect::<Vec<_>>();
    blocks.push(RegistryBlock::Phase(PhaseBlock {
        identity: identity("parent", "Parent"),
        phase_refs: (0..=MAX_PHASE_FANOUT)
            .map(|index| format!("child-{index:03}"))
            .collect(),
        result_from: Some("child-000".to_owned()),
        ..test_phase()
    }));
    let error = ResolvedRegistry::from_blocks(blocks)
        .expect_err("Phase child fan-out beyond the maximum must fail");
    assert!(matches!(
        error,
        RegistryError::PhaseFanoutExceeded { count, max, .. }
            if count == MAX_PHASE_FANOUT + 1 && max == MAX_PHASE_FANOUT
    ));

    let mut shared_tail = phase_chain_blocks(8);
    shared_tail.extend((0..9).map(|index| {
        let child = if index < 8 {
            format!("x-prefix-{:02}", index + 1)
        } else {
            "phase-000".to_owned()
        };
        RegistryBlock::Phase(PhaseBlock {
            identity: identity(
                &format!("x-prefix-{index:02}"),
                &format!("Prefix {index:02}"),
            ),
            phase_refs: vec![child.clone()],
            result_from: Some(child),
            ..test_phase()
        })
    }));
    let error = ResolvedRegistry::from_blocks(shared_tail)
        .expect_err("a cached Phase tail must still count toward the root depth");
    assert!(matches!(
        error,
        RegistryError::PhaseDepthExceeded { depth: 17, max, .. }
            if max == MAX_PHASE_NESTING_DEPTH
    ));
}

#[test]
fn m11_recursive_phase_loop_and_forward_transition_parse() {
    let block = parse_registry_block(
        "phase.yaml",
        r#"phase:
  id: delivery
  name: Delivery
  instruction_refs: []
  tool_refs: []
  phase_refs: [draft, review, publish]
  output:
    type: map
    fields:
      - name: approved
        required: true
        value_contract:
          type: boolean
  result_from: review
  loop:
    max_iterations: 3
    until:
      path:
        - field: approved
      equals:
        type: boolean
        value: true
  transitions:
    - from_phase_ref: draft
      to_phase_ref: publish
      when:
        path:
          - field: approved
        equals:
          type: boolean
          value: true
"#,
    )
    .expect("M1.1 recursive Phase parses");

    let RegistryBlock::Phase(phase) = block else {
        panic!("expected Phase block");
    };
    let value = serde_json::to_value(phase).expect("Phase serializes");
    assert_eq!(
        value["phase_refs"],
        serde_json::json!(["draft", "review", "publish"])
    );
    assert_eq!(value["loop"]["max_iterations"], 3);
    assert_eq!(value["transitions"][0]["to_phase_ref"], "publish");
}
