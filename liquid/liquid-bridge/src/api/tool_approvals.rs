use crate::api::session::{AgentHost, run};
use meta_harness_core::ToolApproval;

impl AgentHost {
    pub fn tool_approvals(&self) -> Result<Vec<ToolApproval>, String> {
        run(self.host.tool_approvals())
    }

    pub fn revoke_tool_approvals(&self, approvals: Vec<ToolApproval>) -> Result<(), String> {
        run(self.host.revoke_tool_approvals(&approvals))
    }
}
