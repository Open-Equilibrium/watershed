use super::{apply_emit_arg, apply_inputs_arg, apply_unique_arg, paired_emit_args};
use flow_agent_core::{EmitMode, RuntimeError};

pub(super) const RESUME_CONTINUE_USAGE: &str =
    "flow resume <conversation-id> [--from-entry <entry-id>] [--inputs <file|->] [--emit jsonl]";
pub(super) const RESUME_INTERRUPTED_USAGE: &str =
    "flow resume <conversation-id> <run-session-id> [--emit jsonl]";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ResumeCommand {
    Continue {
        conversation_id: String,
        emit: EmitMode,
        from_entry: Option<String>,
        inputs: Option<String>,
    },
    Interrupted {
        conversation_id: String,
        emit: EmitMode,
        run_session_id: String,
    },
}

pub(crate) fn resume_args(args: &[String]) -> Result<ResumeCommand, RuntimeError> {
    let conversation_id = args
        .get(1)
        .filter(|value| !value.starts_with('-'))
        .ok_or_else(|| {
            RuntimeError::Usage(format!(
                "usage:\n  {RESUME_CONTINUE_USAGE}\n  {RESUME_INTERRUPTED_USAGE}"
            ))
        })?;
    if !proto::is_valid_session_id(conversation_id) {
        return Err(RuntimeError::Usage("invalid conversation id".to_owned()));
    }
    if args.get(2).is_some_and(|value| !value.starts_with('-')) {
        let (_, run_session_id, emit) = paired_emit_args(args)?;
        return Ok(ResumeCommand::Interrupted {
            conversation_id: conversation_id.to_owned(),
            emit,
            run_session_id: run_session_id.to_owned(),
        });
    }

    let mut emit = EmitMode::Human;
    let mut from_entry = None;
    let mut inputs = None;
    let mut index = 2;
    while index < args.len() {
        let flag = args[index].as_str();
        let value = args
            .get(index + 1)
            .ok_or_else(|| RuntimeError::Usage(format!("missing value for {flag}")))?;
        match flag {
            "--emit" => apply_emit_arg(&mut emit, value)?,
            "--from-entry" => {
                if !proto::is_valid_session_id(value) {
                    return Err(RuntimeError::Usage(
                        "invalid conversation entry id".to_owned(),
                    ));
                }
                apply_unique_arg(&mut from_entry, "--from-entry", value)?;
            }
            "--inputs" => apply_inputs_arg(&mut inputs, value)?,
            _ => return Err(RuntimeError::Usage(format!("unknown argument {flag:?}"))),
        }
        index += 2;
    }
    Ok(ResumeCommand::Continue {
        conversation_id: conversation_id.to_owned(),
        emit,
        from_entry,
        inputs,
    })
}
