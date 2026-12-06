use super::super::load::parse_registry_block;
use super::super::model::{
    BlockIdentity, FlowValue, InstructionBlock, InstructionParameter,
    MAX_REGISTRY_DEFINITION_BYTES, RegistryBlock, ValueContract,
};
use super::super::semantics::validate_registry_block_semantics;
use super::super::values::render_instruction;
use std::collections::BTreeMap;

fn identity(id: &str, name: &str) -> BlockIdentity {
    BlockIdentity {
        id: id.to_owned(),
        name: name.to_owned(),
    }
}

fn parameter(name: &str, value_contract: ValueContract) -> InstructionParameter {
    InstructionParameter {
        name: name.to_owned(),
        value_contract,
    }
}

fn bindings<const N: usize>(entries: [(&str, FlowValue); N]) -> BTreeMap<String, FlowValue> {
    entries
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}

#[test]
fn m11_instruction_parameters_and_closed_value_contracts_parse() {
    let block = parse_registry_block(
        "instruction.yaml",
        "instruction: {id: review-project, name: Review Project, prompt: \"Review {{project}}.\", parameters: [{name: project, value_contract: {type: string, max_length: 256}}]}",
    )
    .expect("M1.1 typed Instruction parses");

    let RegistryBlock::Instruction(instruction) = block else {
        panic!("expected Instruction block");
    };
    let value = serde_json::to_value(instruction).expect("Instruction serializes");
    assert_eq!(value["parameters"][0]["name"], "project");
    assert_eq!(value["parameters"][0]["value_contract"]["type"], "string");
}

#[test]
fn m11_instruction_rendering_requires_exact_typed_parameters() {
    let instruction = InstructionBlock {
        identity: identity("review", "Review"),
        prompt: "Review {{project}} with strict={{strict}}.".to_owned(),
        parameters: vec![
            parameter(
                "project",
                ValueContract::String {
                    max_length: Some(32),
                },
            ),
            parameter("strict", ValueContract::Boolean {}),
        ],
    };
    let parameters = bindings([
        ("project", FlowValue::String("watershed".to_owned())),
        ("strict", FlowValue::Boolean(true)),
    ]);

    assert_eq!(
        render_instruction(&instruction, &parameters, MAX_REGISTRY_DEFINITION_BYTES)
            .expect("parameters render"),
        "Review {\"type\":\"string\",\"value\":\"watershed\"} with strict={\"type\":\"boolean\",\"value\":true}."
    );

    let placeholder_value = bindings([
        ("project", FlowValue::String("{{strict}}".to_owned())),
        ("strict", FlowValue::Boolean(true)),
    ]);
    assert_eq!(
        render_instruction(
            &instruction,
            &placeholder_value,
            MAX_REGISTRY_DEFINITION_BYTES,
        )
        .expect("inserted values are not interpolated again"),
        "Review {\"type\":\"string\",\"value\":\"{{strict}}\"} with strict={\"type\":\"boolean\",\"value\":true}."
    );

    let project = || ("project", FlowValue::String("watershed".to_owned()));
    for (case, parameters) in [
        bindings([project()]),
        bindings([project(), ("strict", FlowValue::String("yes".to_owned()))]),
        bindings([
            project(),
            ("strict", FlowValue::Boolean(true)),
            ("extra", FlowValue::Boolean(true)),
        ]),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(
            render_instruction(&instruction, &parameters, MAX_REGISTRY_DEFINITION_BYTES).is_err(),
            "missing, mistyped or undeclared parameter {case} is rejected"
        );
    }
}

#[test]
fn m11_instruction_semantics_reject_every_placeholder_mismatch() {
    let valid = InstructionBlock {
        identity: identity("review", "Review"),
        prompt: "Review {{project}}.".to_owned(),
        parameters: vec![parameter(
            "project",
            ValueContract::String {
                max_length: Some(32),
            },
        )],
    };
    let edits: [fn(&mut InstructionBlock); 4] = [
        |instruction| instruction.parameters[0].name = "Bad Name".to_owned(),
        |instruction| {
            instruction
                .parameters
                .push(instruction.parameters[0].clone())
        },
        |instruction| {
            instruction.parameters[0].value_contract = ValueContract::Integer {
                min: Some(2),
                max: Some(1),
            }
        },
        |instruction| instruction.prompt = "Review the project.".to_owned(),
    ];
    for edit in edits {
        let mut instruction = valid.clone();
        edit(&mut instruction);
        assert!(
            validate_registry_block_semantics(&RegistryBlock::Instruction(instruction)).is_err()
        );
    }
    for prompt in [
        "Review {{other}}.",
        "Review {{project.",
        "Review {{Bad Name}}.",
        "Review project}}.",
    ] {
        let instruction = InstructionBlock {
            prompt: prompt.to_owned(),
            parameters: Vec::new(),
            ..valid.clone()
        };
        assert!(
            validate_registry_block_semantics(&RegistryBlock::Instruction(instruction)).is_err()
        );
    }
    validate_registry_block_semantics(&RegistryBlock::Instruction(valid))
        .expect("matching typed placeholder is valid");
}

#[test]
fn m11_instruction_rendering_enforces_its_cumulative_byte_limit() {
    let instruction = InstructionBlock {
        identity: identity("bounded", "Bounded"),
        prompt: "{{value}}".repeat(8),
        parameters: vec![parameter(
            "value",
            ValueContract::String {
                max_length: Some(1_024),
            },
        )],
    };
    let value = FlowValue::String("x".repeat(1_024));
    let canonical = proto::canonical_json(&serde_json::to_value(&value).unwrap()).unwrap();
    let parameters = bindings([("value", value)]);
    let exact_bytes = canonical.len() * 8;

    assert_eq!(
        render_instruction(&instruction, &parameters, exact_bytes)
            .expect("exact rendered byte limit must succeed")
            .len(),
        exact_bytes
    );
    render_instruction(&instruction, &parameters, exact_bytes - 1)
        .expect_err("rendering beyond the byte limit must fail");
}
