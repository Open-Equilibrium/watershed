use meta_harness_core::{Block, BlockKind, BlockState};

use crate::api::handoff::BridgeConfigKind;
use crate::api::session::{AgentHost, run};
use crate::api::thread_tools::BridgeHostSets;
use crate::mirror::Mirror;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFollows {
    pub workspace: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCapabilityText {
    pub name: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSkill {
    pub name: String,
    pub files: Vec<BridgeCapabilityText>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCapabilities {
    pub instructions: Vec<BridgeCapabilityText>,
    pub skills: Vec<BridgeSkill>,
    pub mcp_servers: Vec<BridgeCapabilityText>,
    pub sets: Option<BridgeHostSets>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeBlock {
    pub kind: BridgeConfigKind,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeBlockState {
    Applied,
    Pending,
    Differs,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeBlockReport {
    pub kind: BridgeConfigKind,
    pub name: String,
    pub state: BridgeBlockState,
    pub error: Option<String>,
    pub host_text: Option<String>,
    pub host_files: Option<Vec<BridgeCapabilityText>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeValueKeys {
    pub server: String,
    pub env: Vec<String>,
    pub headers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeApplyReport {
    pub blocks: Vec<BridgeBlockReport>,
    pub values: Vec<BridgeValueKeys>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDiagnostic {
    pub line: u32,
    pub column: Option<u32>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCheck {
    pub checked: bool,
    pub reason: Option<String>,
    pub diagnostics: Vec<BridgeDiagnostic>,
}

impl AgentHost {
    pub fn capabilities_follows(&self) -> Result<Option<BridgeFollows>, String> {
        run(self.host.follows()).map(Mirror::mirror)
    }

    pub fn capabilities_follow(&self, follows: BridgeFollows) -> Result<(), String> {
        run(self.host.follow(follows.mirror()))
    }

    pub fn capabilities_apply(
        &self,
        follows: BridgeFollows,
        desired: BridgeCapabilities,
        overwrite: Vec<BridgeBlock>,
    ) -> Result<BridgeApplyReport, String> {
        let (mut blocks, invalid) = desired.blocks();
        let mut overwrite: Vec<Block> = overwrite.mirror();
        overwrite.retain(|block| {
            block.kind != BlockKind::McpServer || !invalid.contains_key(&block.name)
        });
        if !invalid.is_empty() {
            let compared = run(self.host.compare(&follows.workspace, blocks.clone()))?;
            let mut current = run(self.host.config())?.blocks.mcp_servers;
            for entry in compared.blocks {
                if entry.block.kind == BlockKind::McpServer
                    && invalid.contains_key(&entry.block.name)
                    && entry.state == BlockState::Pending
                    && let Some(server) = current.remove(&entry.block.name)
                {
                    blocks.mcp_servers.insert(entry.block.name, server);
                }
            }
        }
        let report = run(self.host.apply(follows.mirror(), blocks, None, overwrite))?;
        BridgeApplyReport::of(report, invalid)
    }

    pub fn capabilities_compare(
        &self,
        workspace: String,
        desired: BridgeCapabilities,
    ) -> Result<BridgeApplyReport, String> {
        let (blocks, invalid) = desired.blocks();
        BridgeApplyReport::of(run(self.host.compare(&workspace, blocks))?, invalid)
    }

    pub fn capabilities_current(&self) -> Result<BridgeCapabilities, String> {
        BridgeCapabilities::of(run(self.host.config())?)
    }

    pub fn capabilities_check(
        &self,
        file: String,
        text: String,
        mcp_server: bool,
    ) -> Result<BridgeCheck, String> {
        run(self.host.check(&file, &text, mcp_server)).map(Mirror::mirror)
    }
}
