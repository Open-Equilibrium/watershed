use crate::{
    AllowedParameterPolicy, CommandPolicy, EnvironmentDefault, EnvironmentPolicy,
    POLICY_VERSION_V0, ParameterValueType, PhaseScope, PolicyArtifact, RuntimeLimits, ToolKind,
    canonical_artifact_json,
};
use serde_json::json;

mod command;
mod environment;

#[test]
fn policy_artifact_rejects_unknown_fields_at_every_capability_object() {
    for pointer in [
        "",
        "/phase_scope/0",
        "/runtime_limits",
        "/commands/0",
        "/commands/0/allowed_parameters/0",
        "/commands/0/environment",
    ] {
        let mut value = serde_json::to_value(valid_policy_artifact("unknown-field"))
            .expect("policy artifact serializes");
        value
            .pointer_mut(pointer)
            .expect("policy object exists")
            .as_object_mut()
            .expect("policy value is an object")
            .insert("future_restriction".to_owned(), json!(true));

        let error = serde_json::from_value::<PolicyArtifact>(value)
            .expect_err("unknown policy fields must fail closed");
        assert!(error.to_string().contains("unknown field"), "{pointer}");
    }
}

#[test]
fn policy_artifact_rejects_inconsistent_versions_scopes_and_duplicates() {
    valid_policy_artifact("tool")
        .validate()
        .expect("the baseline policy is valid");
    let edits: [fn(&mut PolicyArtifact); 6] = [
        |artifact| artifact.policy_version = "1".to_owned(),
        |artifact| artifact.phase_scope[0].tool_ids = vec!["missing-tool".to_owned()],
        |artifact| {
            artifact
                .commands
                .push(valid_command_policy("write-summary"))
        },
        |artifact| artifact.commands.push(valid_command_policy("tool")),
        |artifact| {
            artifact.commands[0].allowed_parameters = vec![
                valid_parameter("--mode", ParameterValueType::None),
                valid_parameter("--mode", ParameterValueType::Integer),
            ]
        },
        |artifact| {
            artifact.phase_scope.push(PhaseScope {
                phase_id: "inspect".to_owned(),
                tool_ids: Vec::new(),
            })
        },
    ];
    for (case, edit) in edits.into_iter().enumerate() {
        let mut artifact = valid_policy_artifact("tool");
        edit(&mut artifact);
        assert!(artifact.validate().is_err(), "case {case}");
    }
}

#[test]
fn policy_artifact_canonical_json_sorts_schema_arrays() {
    let phase = |phase_id: &str| PhaseScope {
        phase_id: phase_id.to_owned(),
        tool_ids: vec!["z-tool".to_owned(), "a-tool".to_owned()],
    };
    let artifact = PolicyArtifact {
        commands: vec![
            command_policy("z-tool", vec!["z", "a"]),
            command_policy("a-tool", vec!["beta", "alpha"]),
        ],
        phase_scope: vec![phase("phase-z"), phase("phase-a")],
        ..valid_policy_artifact("sort")
    };

    let canonical: serde_json::Value =
        serde_json::from_str(&canonical_artifact_json(&artifact).expect("canonical JSON"))
            .expect("canonical artifact is JSON");
    let command = &canonical["commands"][0];

    assert_eq!(command["tool_id"], "a-tool");
    assert_eq!(canonical["commands"][1]["tool_id"], "z-tool");
    assert_eq!(command["allowed_parameters"][0]["name"], "--alpha");
    assert_eq!(
        command["allowed_parameters"][1]["allowed_values"],
        json!(["alpha", "beta"])
    );
    assert_eq!(command["environment"]["allow"], json!(["LANG", "TERM"]));
    assert_eq!(canonical["phase_scope"][0]["phase_id"], "phase-a");
    assert_eq!(
        canonical["phase_scope"][0]["tool_ids"],
        json!(["a-tool", "z-tool"])
    );
}

fn command_policy(tool_id: &str, allowed_values: Vec<&str>) -> CommandPolicy {
    CommandPolicy {
        allowed_parameters: vec![
            AllowedParameterPolicy {
                name: "--beta".to_owned(),
                required: false,
                max: None,
                max_length: None,
                min: None,
                value_pattern: None,
                value_type: ParameterValueType::Enum,
                allowed_values: allowed_values
                    .iter()
                    .map(|value| (*value).to_owned())
                    .collect(),
            },
            AllowedParameterPolicy {
                name: "--alpha".to_owned(),
                required: true,
                max: None,
                max_length: Some(128),
                min: None,
                value_pattern: Some("[a-z]+".to_owned()),
                value_type: ParameterValueType::String,
                allowed_values: Vec::new(),
            },
        ],
        argv: vec!["--second".to_owned(), "--first".to_owned()],
        command_id: format!("{tool_id}-command"),
        environment: EnvironmentPolicy {
            allow: vec!["TERM".to_owned(), "LANG".to_owned()],
            default: EnvironmentDefault::Clear,
        },
        executable: format!("/bin/{tool_id}"),
        script_runtime: None,
        tool_id: tool_id.to_owned(),
        tool_kind: ToolKind::PredefinedCommand,
    }
}

fn valid_policy_artifact(tool_id: &str) -> PolicyArtifact {
    PolicyArtifact {
        commands: vec![valid_command_policy(tool_id)],
        phase_scope: vec![PhaseScope {
            phase_id: "inspect".to_owned(),
            tool_ids: vec![tool_id.to_owned()],
        }],
        policy_version: POLICY_VERSION_V0.to_owned(),
        runtime_limits: RuntimeLimits {
            headless: true,
            timeout_ms: 1000,
        },
        source_flow_definition_id: format!("{tool_id}-flow"),
    }
}

fn valid_command_policy(tool_id: &str) -> CommandPolicy {
    let mut command = command_policy(tool_id, vec!["a"]);
    command.command_id = "agent-echo".to_owned();
    command.executable = "registry:agent-echo".to_owned();
    command
}

fn valid_parameter(name: &str, value_type: ParameterValueType) -> AllowedParameterPolicy {
    let mut parameter = AllowedParameterPolicy {
        name: name.to_owned(),
        required: false,
        max: None,
        max_length: None,
        min: None,
        value_pattern: None,
        value_type,
        allowed_values: Vec::new(),
    };
    match &parameter.value_type {
        ParameterValueType::String => {
            parameter.value_pattern = Some("[a-z]+".to_owned());
            parameter.max_length = Some(64);
        }
        ParameterValueType::Enum => {
            parameter.allowed_values = vec!["fast".to_owned()];
        }
        ParameterValueType::Integer
        | ParameterValueType::None
        | ParameterValueType::WorkspaceRelativePath => {}
    }
    parameter
}
