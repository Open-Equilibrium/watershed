use std::collections::BTreeMap;

use liquid_core::{
    CapabilityEdit, CapabilityFolder, CapabilityKind, CapabilityRef, CapabilitySet, CliEntry,
    CodeReview, FolderKind, InstructionEntry, McpServerEntry, SkillEntry, SkillFile,
};
use meta_harness_core::{
    ApplyReport, Block, BlockKind, BlockReport, BlockState, Blocks, Change, Current, Diagnostic,
    Follows, McpServer, Sent, SentBlock, SyntaxCheck, ValueKeys,
};

use super::{Mirror, mirrors, same_fields, same_kinds};
use crate::api::capabilities::{
    BridgeApplyReport, BridgeBlock, BridgeBlockReport, BridgeBlockState, BridgeCapabilities,
    BridgeCapabilityText, BridgeCheck, BridgeDiagnostic, BridgeFollows, BridgeSent,
    BridgeSentBlock, BridgeSkill, BridgeValueKeys,
};
use crate::api::capabilities_area::{
    BridgeCapabilityEdit, BridgeCapabilityEntry, BridgeCapabilityKind, BridgeCodeReview,
    BridgeSkillEntry,
};
use crate::api::capability_sets::{
    BridgeCapabilityFolder, BridgeCapabilitySet, BridgeCliEntry, BridgeFolderKind,
};
use crate::api::handoff::BridgeConfigKind;

same_kinds! {
    BridgeConfigKind = BlockKind { Instruction, Skill, McpServer }
    BridgeFolderKind = FolderKind { Skill, McpServer, Cli }
    BridgeConfigKind = CapabilityKind { Instruction, Skill, McpServer }
}

same_fields! {
    BridgeFollows = Follows { workspace, name }
    BridgeBlock = Block { kind, name }
    BridgeSent = Sent { workspace, blocks, own }
    BridgeSentBlock = SentBlock { block, id }
}

mirrors! {
    (text: (String, String)) -> BridgeCapabilityText { name: text.0, text: text.1 }
    (skill: (String, BTreeMap<String, String>)) -> BridgeSkill {
        name: skill.0, files: skill.1.mirror(),
    }
    (values: (String, ValueKeys)) -> BridgeValueKeys {
        server: values.0,
        env: values.1.env.into_iter().collect(),
        headers: values.1.headers.into_iter().collect(),
    }
    (diagnostic: Diagnostic) -> BridgeDiagnostic { line, column, message }
    (edit: CapabilityEdit) -> BridgeCapabilityEdit { actor, at }
    (review: CodeReview) -> BridgeCodeReview { code, action, line }
    (skill: SkillEntry) -> BridgeSkillEntry {
        id: skill.page.mirror(), name, description, by_name, edited, files, folder,
    }
    (found: InstructionEntry) -> BridgeCapabilityEntry {
        id: found.page.mirror(), kind: BridgeCapabilityKind::Instruction, name, edited,
        folder: None, skipped_version: None, fixed_version: None,
    }
    (found: McpServerEntry) -> BridgeCapabilityEntry {
        id: found.code.mirror(), kind: BridgeCapabilityKind::McpServer, name, edited,
        folder, skipped_version, fixed_version: None,
    }
    (set: CapabilitySet) -> BridgeCapabilitySet {
        id, name, skill_ids: set.skills.mirror(), server_ids: set.servers.mirror(),
        tools: set.tools.mirror(), edited,
    }
    (cli: CliEntry) -> BridgeCliEntry {
        id, name, command, description, folder, edited,
    }
    (folder: CapabilityFolder) -> BridgeCapabilityFolder { id, kind, name }
}

impl Mirror<(String, ValueKeys)> for BridgeValueKeys {
    fn mirror(self) -> (String, ValueKeys) {
        let keys = ValueKeys {
            env: self.env.into_iter().collect(),
            headers: self.headers.into_iter().collect(),
        };
        (self.server, keys)
    }
}

impl Mirror<(String, String)> for BridgeCapabilityText {
    fn mirror(self) -> (String, String) {
        (self.name, self.text)
    }
}

impl Mirror<BridgeCapabilityEntry> for SkillFile {
    fn mirror(self) -> BridgeCapabilityEntry {
        let (id, kind) = match self.item {
            CapabilityRef::Page(page) => (page.mirror(), BridgeCapabilityKind::SkillPage),
            CapabilityRef::Code(code) => (code.mirror(), BridgeCapabilityKind::SkillCode),
        };
        BridgeCapabilityEntry {
            id,
            kind,
            name: self.path,
            edited: self.edited.mirror(),
            folder: None,
            skipped_version: None,
            fixed_version: None,
        }
    }
}

impl Mirror<BridgeCheck> for SyntaxCheck {
    fn mirror(self) -> BridgeCheck {
        match self {
            Self::Checked(diagnostics) => BridgeCheck {
                checked: true,
                reason: None,
                diagnostics: diagnostics.mirror(),
            },
            Self::NotChecked(reason) => BridgeCheck {
                checked: false,
                reason: Some(reason),
                diagnostics: Vec::new(),
            },
        }
    }
}

pub(crate) type Invalid = BTreeMap<String, String>;

fn server_text(server: &McpServer) -> Result<String, String> {
    serde_json::to_string_pretty(server).map_err(|error| error.to_string())
}

impl BridgeCapabilities {
    pub(crate) fn of(current: Current) -> Result<Self, String> {
        let blocks = current.blocks;
        let servers = blocks.mcp_servers.into_iter();
        Ok(Self {
            instructions: blocks.instructions.mirror(),
            skills: blocks.skills.mirror(),
            mcp_servers: servers
                .map(|(name, server)| {
                    let text = server_text(&server)?;
                    Ok(BridgeCapabilityText { name, text })
                })
                .collect::<Result<_, String>>()?,
            sent: current
                .sets
                .as_ref()
                .and_then(|sets| sets.sent.clone())
                .mirror(),
            sets: current.sets.mirror(),
        })
    }

    pub(crate) fn blocks(self) -> (Blocks, Invalid) {
        let mut blocks = Blocks {
            instructions: self.instructions.mirror(),
            ..Blocks::default()
        };
        for skill in self.skills {
            blocks.skills.insert(skill.name, skill.files.mirror());
        }
        let mut invalid = Invalid::new();
        for BridgeCapabilityText { name, text } in self.mcp_servers {
            match serde_json::from_str::<McpServer>(&text) {
                Ok(server) => {
                    blocks.mcp_servers.insert(name, server);
                }
                Err(error) => {
                    let refusal = format!("The MCP server {name} is not valid: {error}");
                    invalid.insert(name, refusal);
                }
            }
        }
        (blocks, invalid)
    }
}

impl BridgeApplyReport {
    pub(crate) fn of(mut report: ApplyReport, mut invalid: Invalid) -> Result<Self, String> {
        let mut blocks = Vec::new();
        for BlockReport { block, state } in report.blocks {
            let refused = (block.kind == BlockKind::McpServer)
                .then(|| invalid.remove(&block.name))
                .flatten();
            let state = refused.map_or(state, BlockState::Failed);
            let deletes = (block.kind == BlockKind::McpServer)
                .then(|| report.deletes.remove_entry(&block.name))
                .flatten();
            blocks.push(BridgeBlockReport {
                deletes: deletes.mirror(),
                ..BridgeBlockReport::of(block, state)?
            });
        }
        for (name, error) in invalid {
            let kind = BlockKind::McpServer;
            let state = BlockState::Failed(error);
            blocks.push(BridgeBlockReport::of(Block { kind, name }, state)?);
        }
        Ok(Self {
            revision: u32::try_from(report.revision).unwrap_or(u32::MAX),
            blocks,
            newer: report.newer.mirror(),
            values: report.values.mirror(),
        })
    }
}

impl BridgeBlockReport {
    pub(crate) fn on_host(self) -> Result<Change, String> {
        let name = self.name;
        Ok(match self.kind {
            BridgeConfigKind::Instruction => Change::Instruction {
                name,
                text: self.host_text,
            },
            BridgeConfigKind::Skill => Change::Skill {
                name,
                files: self.host_files.mirror(),
            },
            BridgeConfigKind::McpServer => {
                let server = self.host_text.map(|text| serde_json::from_str(&text));
                let server = server.transpose().map_err(|error| error.to_string())?;
                Change::McpServer { name, server }
            }
        })
    }

    fn of(block: Block, state: BlockState) -> Result<Self, String> {
        let mut report = Self {
            kind: block.kind.mirror(),
            name: block.name,
            state: BridgeBlockState::Applied,
            error: None,
            host_text: None,
            host_files: None,
            deletes: None,
        };
        match state {
            BlockState::Applied => {}
            BlockState::Pending => report.state = BridgeBlockState::Pending,
            BlockState::Failed(error) => {
                report.state = BridgeBlockState::Failed;
                report.error = Some(error);
            }
            BlockState::Differs(host) => {
                report.state = BridgeBlockState::Differs;
                match host {
                    Change::Instruction { text, .. } => report.host_text = text,
                    Change::McpServer { server, .. } => {
                        report.host_text = server.as_ref().map(server_text).transpose()?;
                    }
                    Change::Skill { files, .. } => report.host_files = files.mirror(),
                }
            }
        }
        Ok(report)
    }
}
