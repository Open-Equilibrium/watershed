use super::fixture_registry;
use crate::{PolicyArtifact, PolicyCompileError, canonical_artifact_json, compile_policy_artifact};
use std::{fs, path::Path};

#[test]
fn policy_compiler_matches_canonical_fixtures() {
    for fixture in ["smoke-flow", "hello-flow"] {
        let registry = fixture_registry(fixture, fixture);

        let expected = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("fixtures")
                .join(fixture)
                .join("policy.json"),
        )
        .expect("expected policy fixture is readable");
        let expected_artifact: PolicyArtifact =
            serde_json::from_str(&expected).expect("expected policy fixture parses");

        let artifact =
            compile_policy_artifact(&registry, fixture).expect("policy artifact compiles");
        let actual = canonical_artifact_json(&artifact).expect("artifact serializes");

        assert_eq!(actual, expected, "{fixture}");
        assert_eq!(artifact, expected_artifact, "{fixture}");
    }
}

#[test]
fn policy_compiler_reports_a_missing_root_flow() {
    let registry = fixture_registry("smoke-flow", "smoke-flow");

    assert!(matches!(
        compile_policy_artifact(&registry, "missing-flow"),
        Err(PolicyCompileError::MissingFlow(flow)) if flow == "missing-flow"
    ));
}

fn smoke_registry_with_tool(
    update: impl FnOnce(&mut core_script::ToolBlock),
) -> core_script::ResolvedRegistry {
    let source = fixture_registry("smoke-flow", "smoke-flow");
    let mut tool = source.tool_block("echo").expect("echo tool exists").clone();
    update(&mut tool);
    let mut phase = source
        .phase_block("smoke")
        .expect("smoke phase exists")
        .clone();
    phase.instruction_refs.clear();
    core_script::ResolvedRegistry::from_blocks([
        core_script::RegistryBlock::Tool(tool),
        core_script::RegistryBlock::Phase(phase),
        core_script::RegistryBlock::Flow(
            source
                .flow_block("smoke-flow")
                .expect("smoke flow exists")
                .clone(),
        ),
    ])
    .expect("customized smoke registry resolves")
}

#[test]
fn policy_compiler_rejects_unknown_predefined_commands() {
    let registry = smoke_registry_with_tool(|tool| {
        tool.command = core_script::ToolCommand::Predefined {
            command_id: "agent-custom".to_owned(),
            argv: Vec::new(),
        };
    });

    assert!(matches!(
        compile_policy_artifact(&registry, "smoke-flow"),
        Err(PolicyCompileError::InvalidArtifact(_))
    ));
}
