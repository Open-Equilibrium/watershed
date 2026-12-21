use std::collections::BTreeMap;

use meta_harness_core::{
    ApplyReport, Block, BlockKind, BlockReport, BlockState, Blocks, Change, Follows, McpServer,
    SyntaxCheck,
};

use crate::api::handoff::BridgeConfigKind;
use crate::api::session::{AgentHost, run};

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
        Ok(run(self.host.follows())?.map(|follows| BridgeFollows {
            workspace: follows.workspace,
            name: follows.name,
        }))
    }

    pub fn capabilities_follow(&self, follows: BridgeFollows) -> Result<(), String> {
        run(self.host.follow(follows_of(follows)))
    }

    pub fn capabilities_apply(
        &self,
        follows: BridgeFollows,
        desired: BridgeCapabilities,
        overwrite: Vec<BridgeBlock>,
    ) -> Result<BridgeApplyReport, String> {
        let (mut blocks, invalid) = blocks_of(desired);
        let overwrite = overwrite
            .into_iter()
            .map(|block| Block {
                kind: kind_of(block.kind),
                name: block.name,
            })
            .filter(|block| {
                block.kind != BlockKind::McpServer || !invalid.contains_key(&block.name)
            })
            .collect();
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
        let report = run(self
            .host
            .apply(follows_of(follows), blocks, None, overwrite))?;
        report_of(report, invalid)
    }

    pub fn capabilities_compare(
        &self,
        workspace: String,
        desired: BridgeCapabilities,
    ) -> Result<BridgeApplyReport, String> {
        let (blocks, invalid) = blocks_of(desired);
        report_of(run(self.host.compare(&workspace, blocks))?, invalid)
    }

    pub fn capabilities_current(&self) -> Result<BridgeCapabilities, String> {
        let blocks = run(self.host.config())?.blocks;
        Ok(BridgeCapabilities {
            instructions: texts(blocks.instructions),
            skills: blocks
                .skills
                .into_iter()
                .map(|(name, files)| BridgeSkill {
                    name,
                    files: texts(files),
                })
                .collect(),
            mcp_servers: blocks
                .mcp_servers
                .into_iter()
                .map(|(name, server)| {
                    Ok(BridgeCapabilityText {
                        name,
                        text: server_text(&server)?,
                    })
                })
                .collect::<Result<_, String>>()?,
        })
    }

    pub fn capabilities_check(
        &self,
        file: String,
        text: String,
        mcp_server: bool,
    ) -> Result<BridgeCheck, String> {
        Ok(match run(self.host.check(&file, &text, mcp_server))? {
            SyntaxCheck::Checked(diagnostics) => BridgeCheck {
                checked: true,
                reason: None,
                diagnostics: diagnostics
                    .into_iter()
                    .map(|d| BridgeDiagnostic {
                        line: d.line,
                        column: d.column,
                        message: d.message,
                    })
                    .collect(),
            },
            SyntaxCheck::NotChecked(reason) => BridgeCheck {
                checked: false,
                reason: Some(reason),
                diagnostics: Vec::new(),
            },
        })
    }
}

fn follows_of(follows: BridgeFollows) -> Follows {
    Follows {
        workspace: follows.workspace,
        name: follows.name,
    }
}

fn kind_of(kind: BridgeConfigKind) -> BlockKind {
    match kind {
        BridgeConfigKind::Instruction => BlockKind::Instruction,
        BridgeConfigKind::Skill => BlockKind::Skill,
        BridgeConfigKind::McpServer => BlockKind::McpServer,
    }
}

fn blocks_of(desired: BridgeCapabilities) -> (Blocks, BTreeMap<String, String>) {
    let mut blocks = Blocks::default();
    for instruction in desired.instructions {
        blocks
            .instructions
            .insert(instruction.name, instruction.text);
    }
    for skill in desired.skills {
        let files = skill
            .files
            .into_iter()
            .map(|file| (file.name, file.text))
            .collect();
        blocks.skills.insert(skill.name, files);
    }
    let mut invalid = BTreeMap::new();
    for server in desired.mcp_servers {
        match serde_json::from_str::<McpServer>(&server.text) {
            Ok(parsed) => {
                blocks.mcp_servers.insert(server.name, parsed);
            }
            Err(e) => {
                let error = format!("The MCP server {} is not valid: {e}", server.name);
                invalid.insert(server.name, error);
            }
        }
    }
    (blocks, invalid)
}

pub(crate) fn texts(
    entries: impl IntoIterator<Item = (String, String)>,
) -> Vec<BridgeCapabilityText> {
    entries
        .into_iter()
        .map(|(name, text)| BridgeCapabilityText { name, text })
        .collect()
}

fn server_text(server: &McpServer) -> Result<String, String> {
    serde_json::to_string_pretty(server).map_err(|e| e.to_string())
}

fn report_of(
    mut report: ApplyReport,
    mut invalid: BTreeMap<String, String>,
) -> Result<BridgeApplyReport, String> {
    for entry in &mut report.blocks {
        if entry.block.kind == BlockKind::McpServer
            && let Some(error) = invalid.remove(&entry.block.name)
        {
            entry.state = BlockState::Failed(error);
        }
    }
    report
        .blocks
        .extend(invalid.into_iter().map(|(name, error)| BlockReport {
            block: Block {
                kind: BlockKind::McpServer,
                name,
            },
            state: BlockState::Failed(error),
        }));
    let mut blocks = Vec::new();
    for entry in report.blocks {
        let (state, error, host) = match entry.state {
            BlockState::Applied => (BridgeBlockState::Applied, None, None),
            BlockState::Pending => (BridgeBlockState::Pending, None, None),
            BlockState::Failed(error) => (BridgeBlockState::Failed, Some(error), None),
            BlockState::Differs(host) => (BridgeBlockState::Differs, None, Some(host)),
        };
        let (host_text, host_files) = match host {
            Some(Change::Instruction { text, .. }) => (text, None),
            Some(Change::McpServer { server, .. }) => {
                (server.as_ref().map(server_text).transpose()?, None)
            }
            Some(Change::Skill { files, .. }) => (None, files.map(texts)),
            None => (None, None),
        };
        blocks.push(BridgeBlockReport {
            kind: match entry.block.kind {
                BlockKind::Instruction => BridgeConfigKind::Instruction,
                BlockKind::Skill => BridgeConfigKind::Skill,
                BlockKind::McpServer => BridgeConfigKind::McpServer,
            },
            name: entry.block.name,
            state,
            error,
            host_text,
            host_files,
        });
    }
    let values = report
        .values
        .into_iter()
        .map(|(server, keys)| BridgeValueKeys {
            server,
            env: keys.env.into_iter().collect(),
            headers: keys.headers.into_iter().collect(),
        })
        .collect();
    Ok(BridgeApplyReport { blocks, values })
}
