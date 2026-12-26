use std::path::Path;

use liquid_core::LIQUID_AI;
use meta_harness_core::{Block, BlockKind, BlockState, Choices, SetChoice, Sets, ToolChanges};

use crate::api::handoff::BridgeConfigKind;
use crate::api::session::{AgentHost, run};
use crate::api::skills::LiqPaths;
use crate::api::thread_tools::BridgeHostSets;
use crate::mirror::Mirror;
use crate::threads;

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
    pub sent: Option<BridgeSent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSent {
    pub workspace: String,
    pub blocks: Vec<BridgeSentBlock>,
    pub own: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSentBlock {
    pub block: BridgeBlock,
    pub id: Option<String>,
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
    pub deletes: Option<BridgeValueKeys>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeValueKeys {
    pub server: String,
    pub env: Vec<String>,
    pub headers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeApplyReport {
    pub revision: u32,
    pub blocks: Vec<BridgeBlockReport>,
    pub newer: Vec<BridgeBlock>,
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
        seen: Vec<BridgeBlockReport>,
        leave: Vec<BridgeBlock>,
    ) -> Result<BridgeApplyReport, String> {
        self.capabilities_apply_in(&threads::folder()?, follows, desired, (seen, leave))
    }

    pub(crate) fn capabilities_apply_in(
        &self,
        folder: &Path,
        follows: BridgeFollows,
        desired: BridgeCapabilities,
        (seen, leave): (Vec<BridgeBlockReport>, Vec<BridgeBlock>),
    ) -> Result<BridgeApplyReport, String> {
        let liq = LiqPaths::of(self)?;
        let leave: Vec<Block> = leave.mirror();
        let mut sets: Option<Sets> = desired.sets.clone().mirror();
        if let Some(sets) = &mut sets {
            sets.sent = desired.sent.clone().mirror();
            self.keep_built_in_threads_without_a_set(folder)?;
        }
        let (blocks, invalid) = desired.blocks();
        let mut blocks = liq.sent(blocks);
        let sendable = |found: &BridgeBlockReport| {
            found.kind != BridgeConfigKind::McpServer || !invalid.contains_key(&found.name)
        };
        let seen: Vec<_> = seen.into_iter().filter(sendable).collect();
        let deletes = seen.iter().filter_map(|found| found.deletes.clone());
        let deletes = deletes.map(Mirror::mirror).collect();
        let seen = seen.into_iter();
        let seen = seen.map(|found| Ok(liq.sent_change(found.on_host()?)));
        let seen = seen.collect::<Result<Vec<_>, String>>()?;
        let ours = capability_rules::LIQUID_SKILLS
            .into_iter()
            .map(|name| Block {
                kind: BlockKind::Skill,
                name: name.to_owned(),
            });
        if !invalid.is_empty() {
            let compared = run(self.host.compare(&follows.workspace, blocks.clone()))?;
            let mut current = run(self.host.config())?.blocks.mcp_servers;
            for entry in compared.blocks {
                if entry.block.kind == BlockKind::McpServer
                    && invalid.contains_key(&entry.block.name)
                    && entry.state == BlockState::Pending
                    && !leave.contains(&entry.block)
                    && let Some(server) = current.remove(&entry.block.name)
                {
                    blocks.mcp_servers.insert(entry.block.name, server);
                }
            }
        }
        let choices = Choices {
            overwrite: ours.collect(),
            seen,
            leave,
            deletes,
        };
        let report = run(self.host.apply(follows.mirror(), blocks, sets, choices))?;
        BridgeApplyReport::of(liq.read_report(report), invalid)
    }

    pub fn capabilities_compare(
        &self,
        workspace: String,
        desired: BridgeCapabilities,
    ) -> Result<BridgeApplyReport, String> {
        let liq = LiqPaths::of(self)?;
        let (blocks, invalid) = desired.blocks();
        let report = run(self.host.compare(&workspace, liq.sent(blocks)))?;
        BridgeApplyReport::of(liq.read_report(report), invalid)
    }

    pub fn capabilities_current(&self) -> Result<BridgeCapabilities, String> {
        let mut current = run(self.host.config())?;
        current.blocks = LiqPaths::of(self)?.read(current.blocks);
        BridgeCapabilities::of(current)
    }

    pub fn capabilities_check(
        &self,
        file: String,
        text: String,
        mcp_server: bool,
    ) -> Result<BridgeCheck, String> {
        run(self.host.check(&file, &text, mcp_server)).map(Mirror::mirror)
    }

    fn keep_built_in_threads_without_a_set(&self, folder: &Path) -> Result<(), String> {
        let built_in = threads::threads_of(folder, LIQUID_AI);
        if built_in.is_empty() || run(self.host.sets())?.sets.is_some() {
            return Ok(());
        }
        for listed in run(self.host.threads())? {
            if listed.thread.archived || !built_in.contains(&listed.thread.id) {
                continue;
            }
            let project = run(self.host.project(Path::new(&listed.root)))?;
            let thread = run(project.open(&listed.thread.id))?;
            run(thread.set_tools(SetChoice::None, ToolChanges::default(), Default::default()))?;
        }
        Ok(())
    }
}
