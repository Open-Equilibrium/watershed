use super::validate_paired_session_ids;
use flow_agent_core::RuntimeError;

pub(super) const RECONCILE_TOOL_USAGE: &str =
    "flow reconcile-tool <conversation-id> <run-session-id> --result <file|->";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ReconcileToolCommand {
    pub(crate) conversation_id: String,
    pub(crate) run_session_id: String,
    pub(crate) result: String,
}

pub(crate) fn reconcile_tool_args(args: &[String]) -> Result<ReconcileToolCommand, RuntimeError> {
    let [
        command,
        conversation_id,
        run_session_id,
        result_flag,
        result,
    ] = args
    else {
        return Err(usage_error());
    };
    if command != "reconcile-tool" || result_flag != "--result" {
        return Err(usage_error());
    }
    validate_paired_session_ids(conversation_id, run_session_id)?;
    Ok(ReconcileToolCommand {
        conversation_id: conversation_id.clone(),
        run_session_id: run_session_id.clone(),
        result: result.clone(),
    })
}

fn usage_error() -> RuntimeError {
    RuntimeError::Usage(format!("usage: {RECONCILE_TOOL_USAGE}"))
}
