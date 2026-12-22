use crate::api::session::{AgentHost, run};
use crate::mirror::Mirror;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeToolApproval {
    pub project_id: String,
    pub instance: String,
    pub server: String,
    pub tool: String,
    pub project: String,
    pub provider: String,
}

impl AgentHost {
    pub fn tool_approvals(&self) -> Result<Vec<BridgeToolApproval>, String> {
        run(self.host.tool_approvals()).map(Mirror::mirror)
    }

    pub fn revoke_tool_approvals(&self, approvals: Vec<BridgeToolApproval>) -> Result<(), String> {
        run(self.host.revoke_tool_approvals(&approvals.mirror()))
    }
}
