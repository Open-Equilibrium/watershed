use super::{
    Common, ContentSource, Cursor, parse_bool, parse_number, set_once, set_once_with, unknown,
};
use core_script::{
    AllowedParameter, ParameterValueType, RegistryBlockKind, ScriptRuntime, ToolBlock, ToolCommand,
    ToolKind,
};
use flow_agent_core::RuntimeError;
use std::path::Path;

pub(super) const USAGE: &str = concat!(
    "Usage:\n",
    "  flow create tool --id ID --name NAME --tool-kind predefined-command ",
    "--command-id ID [--argv TOKEN]... ",
    "[TOOL_OPTIONS]\n",
    "  flow create tool --id ID --name NAME --tool-kind own-script ",
    "<--script-body-file PATH|--script-body-stdin> ",
    "[TOOL_OPTIONS]\n",
    "\n",
    "TOOL_OPTIONS:\n",
    "  [--parameter --parameter-name NAME ",
    "--parameter-value-type <none|string|enum|integer|workspace-relative-path> ",
    "--parameter-required <true|false> [--parameter-allowed-value VALUE]... ",
    "[--parameter-value-pattern REGEX] [--parameter-max-length N] ",
    "[--parameter-min I64] [--parameter-max I64] --end-parameter]...\n",
);

#[derive(Default)]
struct Fields {
    common: Common,
    tool_kind: Option<ToolKind>,
    command_id: Option<String>,
    argv: Vec<String>,
    script_body: Option<ContentSource>,
    parameters: Vec<AllowedParameter>,
}

pub(super) fn parse(workspace: &Path, args: &[String]) -> Result<ToolBlock, RuntimeError> {
    let mut cursor = Cursor::new(args);
    let mut fields = Fields::default();
    while let Some(flag) = cursor.next() {
        match flag {
            "--id" | "--name" => fields.common.take(flag, cursor.value(flag)?.to_owned())?,
            "--tool-kind" => {
                let value = cursor.value(flag)?;
                let kind = ToolKind::parse(value)
                    .ok_or_else(|| RuntimeError::Usage(format!("invalid --tool-kind {value:?}")))?;
                set_once(&mut fields.tool_kind, kind, flag)?;
            }
            "--command-id" => {
                set_once(&mut fields.command_id, cursor.value(flag)?.to_owned(), flag)?
            }
            "--argv" => fields.argv.push(cursor.value(flag)?.to_owned()),
            "--script-body-file" => set_once_with(&mut fields.script_body, flag, || {
                Ok(ContentSource::File(cursor.value(flag)?.to_owned()))
            })?,
            "--script-body-stdin" => {
                set_once_with(&mut fields.script_body, flag, || Ok(ContentSource::Stdin))?
            }
            "--parameter" => fields.parameters.push(parse_parameter(&mut cursor)?),
            other => return Err(unknown(other)),
        }
    }
    let identity = fields.common.finish(RegistryBlockKind::Tool)?;
    let tool_kind = fields
        .tool_kind
        .ok_or_else(|| RuntimeError::Usage("missing --tool-kind".to_owned()))?;
    let (command, script_runtime, script_body) = match tool_kind {
        ToolKind::PredefinedCommand => {
            if fields.script_body.is_some() {
                return Err(RuntimeError::Usage(
                    "script body is invalid for predefined-command".to_owned(),
                ));
            }
            (
                ToolCommand::Predefined {
                    command_id: fields
                        .command_id
                        .ok_or_else(|| RuntimeError::Usage("missing --command-id".to_owned()))?,
                    argv: fields.argv,
                },
                None,
                None,
            )
        }
        ToolKind::OwnScript => {
            if fields.command_id.is_some() || !fields.argv.is_empty() {
                return Err(RuntimeError::Usage(
                    "command flags are invalid for own-script".to_owned(),
                ));
            }
            let source = fields
                .script_body
                .ok_or_else(|| RuntimeError::Usage("missing script body source".to_owned()))?;
            (
                ToolCommand::OwnScript(core_script::own_script_command_id(&identity.id)),
                Some(ScriptRuntime::PosixSh),
                Some(source),
            )
        }
    };
    let script_body = script_body
        .map(|source| source.read(workspace))
        .transpose()?;
    Ok(ToolBlock {
        identity,
        tool_kind,
        command,
        script_runtime,
        script_body,
        allowed_parameters: fields.parameters,
    })
}

pub(super) fn parse_parameter(cursor: &mut Cursor<'_>) -> Result<AllowedParameter, RuntimeError> {
    cursor.expect("--parameter-name")?;
    let name = cursor.value("--parameter-name")?.to_owned();
    cursor.expect("--parameter-value-type")?;
    let value = cursor.value("--parameter-value-type")?;
    let value_type = ParameterValueType::parse(value)
        .ok_or_else(|| RuntimeError::Usage(format!("invalid parameter value type {value:?}")))?;
    cursor.expect("--parameter-required")?;
    let required = parse_bool(
        cursor.value("--parameter-required")?,
        "--parameter-required",
    )?;
    let mut parameter = AllowedParameter {
        name,
        value_type,
        required,
        allowed_values: Vec::new(),
        value_pattern: None,
        max_length: None,
        min: None,
        max: None,
    };
    loop {
        match cursor.peek() {
            Some("--parameter-allowed-value") => {
                cursor.next();
                parameter
                    .allowed_values
                    .push(cursor.value("--parameter-allowed-value")?.to_owned());
            }
            Some("--parameter-value-pattern") => {
                cursor.next();
                set_once(
                    &mut parameter.value_pattern,
                    cursor.value("--parameter-value-pattern")?.to_owned(),
                    "--parameter-value-pattern",
                )?;
            }
            Some("--parameter-max-length") => {
                cursor.next();
                let value = parse_number(
                    cursor.value("--parameter-max-length")?,
                    "--parameter-max-length",
                )?;
                set_once(&mut parameter.max_length, value, "--parameter-max-length")?;
            }
            Some("--parameter-min") => {
                cursor.next();
                let value = parse_number(cursor.value("--parameter-min")?, "--parameter-min")?;
                set_once(&mut parameter.min, value, "--parameter-min")?;
            }
            Some("--parameter-max") => {
                cursor.next();
                let value = parse_number(cursor.value("--parameter-max")?, "--parameter-max")?;
                set_once(&mut parameter.max, value, "--parameter-max")?;
            }
            Some("--end-parameter") => {
                cursor.next();
                break;
            }
            Some(other) => {
                return Err(RuntimeError::Usage(format!(
                    "unexpected parameter field {other:?}"
                )));
            }
            None => return Err(RuntimeError::Usage("missing --end-parameter".to_owned())),
        }
    }
    Ok(parameter)
}
