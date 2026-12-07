use super::super::model::{
    BlockIdentity, FlowValue, InstructionBlock, InstructionParameter, RegistryBlock, ValueContract,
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
