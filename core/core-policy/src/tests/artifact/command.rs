use super::{valid_parameter, valid_policy_artifact};
use crate::{AllowedParameterPolicy, CommandPolicy, ParameterValueType, PolicyArtifact, ToolKind};

fn edit_command(
    mut artifact: PolicyArtifact,
    edit: impl FnOnce(&mut CommandPolicy),
) -> PolicyArtifact {
    edit(&mut artifact.commands[0]);
    artifact
}

fn policy_with_parameter(
    name: &str,
    value_type: ParameterValueType,
    edit: impl FnOnce(&mut AllowedParameterPolicy),
) -> PolicyArtifact {
    let mut parameter = valid_parameter(name, value_type);
    edit(&mut parameter);
    let mut artifact = valid_policy_artifact("parameter-tool");
    artifact.commands[0].allowed_parameters = vec![parameter];
    artifact
}

fn own_script_policy_artifact(tool_id: &str) -> PolicyArtifact {
    edit_command(valid_policy_artifact(tool_id), |command| {
        command.argv.clear();
        command.command_id = format!("script:{tool_id}");
        command.executable = "runner:posix-sh".to_owned();
        command.script_runtime = Some(core_script::ScriptRuntime::PosixSh);
        command.tool_kind = ToolKind::OwnScript;
    })
}

#[test]
fn policy_artifact_rejects_mismatched_command_shapes() {
    own_script_policy_artifact("write-summary")
        .validate()
        .expect("the own-script baseline is valid");
    let predefined: [fn(&mut CommandPolicy); 4] = [
        |command| command.script_runtime = Some(core_script::ScriptRuntime::PosixSh),
        |command| command.command_id = "1-agent-read".to_owned(),
        |command| {
            command.command_id = "agent-custom".to_owned();
            command.executable = "registry:agent-custom".to_owned();
        },
        |command| command.command_id = "agent-read".to_owned(),
    ];
    let own_script: [fn(&mut CommandPolicy); 4] = [
        |command| command.command_id = "script:other-tool".to_owned(),
        |command| command.script_runtime = None,
        |command| command.argv = vec!["-c".to_owned()],
        |command| command.executable = "registry:agent-echo".to_owned(),
    ];

    for (base, edits) in [
        (valid_policy_artifact("read-file"), predefined),
        (own_script_policy_artifact("write-summary"), own_script),
    ] {
        for (case, edit) in edits.into_iter().enumerate() {
            assert!(
                edit_command(base.clone(), edit).validate().is_err(),
                "{} case {case}",
                base.commands[0].tool_id
            );
        }
    }
}

#[test]
fn policy_artifact_enforces_allowed_parameter_constraints() {
    for value_type in ParameterValueType::ALL {
        policy_with_parameter("--value", value_type, |_| {})
            .validate()
            .expect("valid parameter constraints");
    }

    type ParameterEdit = fn(&mut AllowedParameterPolicy);
    let cases: [(&str, ParameterValueType, ParameterEdit); 15] = [
        ("file", ParameterValueType::Enum, |_| {}),
        ("--alpha", ParameterValueType::String, |parameter| {
            parameter.max_length = None
        }),
        ("--beta", ParameterValueType::Enum, |parameter| {
            parameter.allowed_values.clear()
        }),
        ("--name", ParameterValueType::String, |parameter| {
            parameter.allowed_values = vec!["alice".to_owned()]
        }),
        ("--name", ParameterValueType::String, |parameter| {
            parameter.min = Some(1)
        }),
        ("--mode", ParameterValueType::Enum, |parameter| {
            parameter.value_pattern = Some("[a-z]+".to_owned());
            parameter.max_length = Some(16);
        }),
        ("--count", ParameterValueType::Integer, |parameter| {
            parameter.allowed_values = vec!["1".to_owned()]
        }),
        ("--count", ParameterValueType::Integer, |parameter| {
            parameter.value_pattern = Some("[0-9]+".to_owned())
        }),
        ("--count", ParameterValueType::Integer, |parameter| {
            parameter.min = Some(10);
            parameter.max = Some(1);
        }),
        ("--dry-run", ParameterValueType::None, |parameter| {
            parameter.allowed_values = vec!["true".to_owned()]
        }),
        ("--dry-run", ParameterValueType::None, |parameter| {
            parameter.value_pattern = Some("^(true|false)$".to_owned());
            parameter.max_length = Some(5);
        }),
        (
            "--path",
            ParameterValueType::WorkspaceRelativePath,
            |parameter| parameter.allowed_values = vec!["out/summary.txt".to_owned()],
        ),
        (
            "--path",
            ParameterValueType::WorkspaceRelativePath,
            |parameter| {
                parameter.value_pattern = Some("^[A-Za-z0-9_./-]+$".to_owned());
                parameter.max_length = Some(128);
                parameter.min = Some(1);
            },
        ),
        ("--value", ParameterValueType::String, |parameter| {
            parameter.value_pattern = Some("[".to_owned())
        }),
        (
            "--value",
            ParameterValueType::WorkspaceRelativePath,
            |parameter| parameter.value_pattern = Some("[".to_owned()),
        ),
    ];
    for (name, value_type, edit) in cases {
        assert!(
            policy_with_parameter(name, value_type.clone(), edit)
                .validate()
                .is_err(),
            "{name} {value_type:?}"
        );
    }
}
