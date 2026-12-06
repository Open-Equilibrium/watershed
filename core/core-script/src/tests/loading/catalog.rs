use super::super::super::error::RegistryError;
use super::super::super::load::{load_flow_registry_from_root, parse_registry_block};
use super::super::super::model::{
    FlowBlock, MAX_REGISTRY_DEFINITION_BYTES, PhaseBlock, RegistryBlock,
};
use super::super::{
    assert_missing_reference, load_registry, registry_location, starting_phase, temp_registry_dir,
    test_flow, test_phase,
};
use super::write_registry_file;
use serde_json::Value;

#[test]
fn flow_registry_retains_the_unique_transitive_definition_closure() {
    let root = temp_registry_dir("scoped-registry");
    for (index, source) in [
        "flow:\n  id: root\n  name: Root\n  phase_refs: [starting-phase]\n",
        "phase:\n  id: starting-phase\n  name: StartingPhase\n  instruction_refs: [shared-instruction]\n  tool_refs: [endpoint-tool]\n  subflows:\n    - flow: child\n      start: llm\n    - flow: child\n      start:\n        each: items\n  output:\n    type: string\n",
        "flow:\n  id: child\n  name: Child\n  phase_refs: [shared-phase]\n",
        "phase:\n  id: shared-phase\n  name: SharedPhase\n  instruction_refs: [shared-instruction]\n  tool_refs: [endpoint-tool]\n  output:\n    type: string\n",
        "instruction:\n  id: shared-instruction\n  name: SharedInstruction\n  prompt: Shared\n",
        "tool:\n  id: endpoint-tool\n  name: EndpointTool\n  tool_kind: predefined-command\n  command:\n    command_id: read-file\n    argv: []\n  allowed_parameters: []\n",
        "instruction:\n  id: unused\n  name: Unused\n  prompt: Not retained\n",
    ]
    .into_iter()
    .enumerate()
    {
        write_registry_file(&root, &format!("{index}.yaml"), source);
    }
    let (workspace, registry_root) = registry_location(&root);

    let registry = load_flow_registry_from_root(workspace, registry_root, "Root")
        .expect("reachable registry loads by root name");
    let value: Value = serde_json::from_str(
        &registry
            .canonical_json()
            .expect("scoped registry canonicalizes"),
    )
    .expect("canonical registry is JSON");

    assert!(registry.flow_block("root").is_some());
    assert!(registry.flow_block("child").is_some());
    assert!(registry.tool_block("endpoint-tool").is_some());
    assert!(registry.instruction_block("unused").is_none());
    assert_eq!(
        value["flows"].as_object().map(serde_json::Map::len),
        Some(2)
    );
    assert_eq!(
        value["instructions"].as_object().map(serde_json::Map::len),
        Some(1),
        "one definition is retained when root and repeated subflows share it"
    );
}

#[test]
fn flow_registry_reports_a_missing_reachable_definition_from_its_owner() {
    let root = temp_registry_dir("scoped-registry-missing-reference");
    write_registry_file(
        &root,
        "root.yaml",
        "flow:\n  id: root\n  name: Root\n  phase_refs: [missing]\n",
    );

    let error = load_registry(&root).expect_err("missing reachable phase is rejected");

    assert!(matches!(
        error,
        RegistryError::MissingReference {
            from_kind: "flow",
            from_id,
            reference_kind: "phase",
            reference,
        } if from_id == "root" && reference == "missing"
    ));
}

#[test]
fn definition_text_limit_counts_utf8_bytes() {
    let prompt = |text: &str| {
        parse_registry_block(
            "multibyte-prompt.yaml",
            &format!(
                "instruction:\n  id: multibyte-prompt\n  name: MultibytePrompt\n  prompt: {text}\n"
            ),
        )
    };
    let boundary = "é".repeat(MAX_REGISTRY_DEFINITION_BYTES / "é".len());

    let RegistryBlock::Instruction(instruction) =
        prompt(&boundary).expect("definition limit counts UTF-8 bytes")
    else {
        panic!("expected instruction block");
    };
    assert_eq!(instruction.prompt.len(), MAX_REGISTRY_DEFINITION_BYTES);
    prompt(&format!("{boundary}é")).expect_err("one more UTF-8 character exceeds the limit");
}

#[test]
fn registry_reference_validation_reports_each_missing_reference_shape() {
    for (reference_kind, blocks) in [
        (
            "instruction",
            vec![RegistryBlock::Phase(PhaseBlock {
                instruction_refs: vec!["missing-instruction".to_owned()],
                ..test_phase()
            })],
        ),
        (
            "tool",
            vec![RegistryBlock::Phase(PhaseBlock {
                tool_refs: vec!["missing-tool".to_owned()],
                ..test_phase()
            })],
        ),
        (
            "phase",
            vec![RegistryBlock::Flow(FlowBlock {
                phase_refs: vec!["missing-phase".to_owned()],
                ..test_flow()
            })],
        ),
        (
            "flow",
            vec![
                RegistryBlock::Phase(starting_phase("phase", vec!["missing-flow".to_owned()])),
                RegistryBlock::Flow(test_flow()),
            ],
        ),
    ] {
        assert_missing_reference(blocks, reference_kind);
    }
}
