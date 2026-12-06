use super::super::helpers::empty_workspace;
use super::support::{authoring_workspace, padded_instruction};
use crate::runtime::m11_budget_evidence::maximum_tool;
use crate::runtime::types::RuntimeError;
use crate::{create_global_registry_block, validate_global_registry};
use core_script::{
    MAX_REGISTRY_ENTRIES, MAX_REGISTRY_FILE_BYTES, MAX_REGISTRY_TOTAL_BYTES, RegistryBlock,
    ToolCommand, parse_registry_block,
};
use std::{fs, path::Path};

#[test]
fn authoring_rejects_a_hardlinked_global_config_before_publication() {
    let workspace = authoring_workspace("authoring-hardlinked-config");
    let outside = empty_workspace("authoring-hardlinked-config-outside");
    let config_path = workspace.join("config.yaml");
    let outside_config = outside.join("config.yaml");
    fs::write(&outside_config, "registry_root: registry\n").expect("outside config writes");
    fs::remove_file(&config_path).expect("global config removes");
    fs::hard_link(&outside_config, &config_path).expect("global config hard links");

    let error = create_global_registry_block(maximum_tool())
        .expect_err("hardlinked config is rejected before authoring publication");

    assert!(
        matches!(&error, RuntimeError::Protocol(message) if message.contains("hard-linked")),
        "unexpected error: {error:?}"
    );
    assert!(!workspace.join("registry/tools/maximum-tool.yaml").exists());
}

#[test]
fn authoring_publish_is_atomic_for_missing_duplicate_and_oversized_definitions() {
    let workspace = authoring_workspace("authoring-publish-atomicity");
    fs::remove_dir(workspace.join("registry/tools")).expect("Tool directory is removed");
    let block = maximum_tool();
    let error = create_global_registry_block(block.clone())
        .expect_err("missing kind directory is rejected");
    assert_eq!(error.exit_code(), 65);
    assert!(error.to_string().contains("does not exist"), "{error}");
    assert!(!workspace.join("registry/tools/maximum-tool.yaml").exists());

    fs::create_dir(workspace.join("registry/tools")).expect("Tool directory is restored");
    create_global_registry_block(block.clone()).expect("first publication succeeds");
    let persisted = fs::read(workspace.join("registry/tools/maximum-tool.yaml"))
        .expect("published definition is readable");
    let error = create_global_registry_block(block.clone())
        .expect_err("duplicate publication never overwrites");
    assert!(matches!(
        error,
        RuntimeError::DefinitionExists {
            definition_kind: "tool",
            ref definition_id,
            ..
        } if definition_id == "maximum-tool"
    ));
    assert_eq!(
        fs::read(workspace.join("registry/tools/maximum-tool.yaml"))
            .expect("definition remains readable"),
        persisted
    );

    let mut oversized = block;
    let RegistryBlock::Tool(tool) = &mut oversized else {
        unreachable!("fixture is a Tool")
    };
    let ToolCommand::Predefined { argv, .. } = &mut tool.command else {
        unreachable!("fixture is predefined")
    };
    argv[0].push('x');
    let error = create_global_registry_block(oversized)
        .expect_err("generated definition byte budget is enforced before publication");
    assert!(
        error.to_string().contains("generated registry definition"),
        "{error}"
    );
}

#[test]
fn authoring_definition_budget() {
    let workspace = authoring_workspace("authoring-definition-budget");
    let path = workspace.join("registry/instructions/instruction.yaml");
    let limit = usize::try_from(MAX_REGISTRY_FILE_BYTES).expect("file limit fits usize");
    fs::write(&path, padded_instruction("definition-limit", limit))
        .expect("boundary definition is written");

    validate_global_registry(None).expect("128 KiB definition is accepted");

    fs::write(&path, padded_instruction("definition-limit", limit + 1))
        .expect("excess definition is written");
    let error = validate_global_registry(None).expect_err("128 KiB plus one byte is rejected");
    assert!(error.to_string().contains("131073"), "{error}");
}

#[test]
fn authoring_registry_byte_budget() {
    let workspace = authoring_workspace("authoring-registry-byte-budget");
    let per_entry = usize::try_from(MAX_REGISTRY_TOTAL_BYTES).expect("registry limit fits usize")
        / MAX_REGISTRY_ENTRIES;
    write_instruction_entries(&workspace, "byte", MAX_REGISTRY_ENTRIES, per_entry);

    validate_global_registry(None).expect("16 MiB registry is accepted");

    let first = workspace.join("registry/instructions/byte-0000.yaml");
    fs::write(&first, padded_instruction("byte-0000", per_entry + 1))
        .expect("excess registry byte is written");
    let error = validate_global_registry(None).expect_err("16 MiB plus one byte is rejected");
    assert!(error.to_string().contains("16777217"), "{error}");
}

#[test]
fn authoring_registry_entry_budget() {
    let workspace = authoring_workspace("authoring-registry-entry-budget");
    write_instruction_entries(&workspace, "entry", MAX_REGISTRY_ENTRIES, 128);

    validate_global_registry(None).expect("1,024 definitions are accepted");
    let error = create_global_registry_block(maximum_tool())
        .expect_err("authoring cannot publish definition 1,025");
    assert!(error.to_string().contains("entry count"), "{error}");
    assert!(!workspace.join("registry/tools/maximum-tool.yaml").exists());

    fs::write(
        workspace.join("registry/instructions/entry-excess.yaml"),
        padded_instruction("entry-excess", 128),
    )
    .expect("excess registry entry is written");
    let error = validate_global_registry(None).expect_err("definition 1,025 is rejected");
    assert!(error.to_string().contains("1025"), "{error}");
}

#[test]
fn authoring_transaction_roundtrip() {
    let _workspace = authoring_workspace("authoring-transaction-roundtrip");
    let block = maximum_tool();

    let path = create_global_registry_block(block.clone()).expect("Tool is published");

    let bytes = fs::read(&path).expect("published Tool is readable");
    assert_eq!(
        bytes.len(),
        usize::try_from(MAX_REGISTRY_FILE_BYTES).unwrap()
    );
    let source = String::from_utf8(bytes).expect("published Tool is UTF-8");
    assert_eq!(
        parse_registry_block("maximum-tool.yaml", &source).expect("published Tool reloads"),
        block
    );
    validate_global_registry(None).expect("published registry validates");
}

fn write_instruction_entries(workspace: &Path, prefix: &str, count: usize, bytes: usize) {
    for index in 0..count {
        let id = format!("{prefix}-{index:04}");
        fs::write(
            workspace.join(format!("registry/instructions/{id}.yaml")),
            padded_instruction(&id, bytes),
        )
        .expect("boundary registry entry is written");
    }
}
