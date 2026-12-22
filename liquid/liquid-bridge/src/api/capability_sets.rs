use liquid_core::{CapabilityNames, CapabilityRef, CliId, FolderItem, Mutation, SetId};

use super::capabilities::BridgeBlock;
use super::capabilities_area::{BridgeCapabilityEdit, created};
use super::handoff::BridgeConfigKind;
use super::replica::LiquidWorkspace;
use crate::given::given;
use crate::message::message;
use crate::mirror::Mirror;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCapabilitySet {
    pub id: String,
    pub name: String,
    pub skill_ids: Vec<String>,
    pub server_ids: Vec<String>,
    pub edited: Option<BridgeCapabilityEdit>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCliEntry {
    pub id: String,
    pub name: String,
    pub command: String,
    pub description: String,
    pub folder: Option<String>,
    pub edited: Option<BridgeCapabilityEdit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeFolderKind {
    Skill,
    McpServer,
    Cli,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCapabilityFolder {
    pub id: String,
    pub kind: BridgeFolderKind,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSetLeft {
    pub name: String,
    pub entry: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGone {
    pub removed: Vec<BridgeBlock>,
    pub undone: Vec<BridgeBlock>,
}

fn blocks(names: CapabilityNames) -> Vec<BridgeBlock> {
    [
        (BridgeConfigKind::Instruction, names.instructions),
        (BridgeConfigKind::Skill, names.skills),
        (BridgeConfigKind::McpServer, names.mcp_servers),
    ]
    .into_iter()
    .flat_map(|(kind, names)| {
        names
            .into_iter()
            .map(move |name| BridgeBlock { kind, name })
    })
    .collect()
}

impl LiquidWorkspace {
    pub fn capabilities_untouched(&self) -> Result<bool, String> {
        self.ask(|workspace| workspace.capabilities_untouched())
    }

    pub fn capabilities_gone(&self) -> Result<BridgeGone, String> {
        let gone = self.ask(|workspace| workspace.gone_capabilities())?;
        Ok(BridgeGone {
            removed: blocks(gone.removed),
            undone: blocks(gone.undone),
        })
    }

    pub fn capabilities_unknown_sets(&self, set_ids: Vec<String>) -> Result<Vec<String>, String> {
        self.ask(|workspace| workspace.unknown_sets(&set_ids))
    }

    pub fn capabilities_new_set(&self, name: String) -> Result<String, String> {
        let id = SetId::new().map_err(message)?;
        created(self.done(Mutation::CreateSet { name, id })?)
    }

    pub fn capabilities_rename_set(&self, set_id: String, name: String) -> Result<(), String> {
        let set = given(&set_id, "set")?;
        self.ensure(Mutation::RenameSet { set, name })
    }

    pub fn capabilities_delete_set(&self, set_id: String) -> Result<(), String> {
        let set = given(&set_id, "set")?;
        self.done(Mutation::DeleteSet { set }).map(drop)
    }

    pub fn capabilities_switch_in_set(
        &self,
        set_id: String,
        item: String,
        enabled: bool,
    ) -> Result<(), String> {
        let set = given(&set_id, "set")?;
        let entry = self.item(&item)?;
        self.ensure(Mutation::SwitchSetEntry {
            set,
            entry,
            on: enabled,
        })
    }

    pub fn capabilities_set_default_set(&self, set_id: Option<String>) -> Result<(), String> {
        let set = given(&set_id, "set")?;
        self.ensure(Mutation::SetDefaultSet { set })
    }

    pub fn capabilities_new_cli(
        &self,
        name: String,
        command: String,
        description: String,
    ) -> Result<String, String> {
        created(self.done(Mutation::NewCli {
            name,
            command,
            description,
            id: CliId::new().map_err(message)?,
        })?)
    }

    pub fn capabilities_edit_cli(
        &self,
        cli: String,
        name: String,
        command: String,
        description: String,
    ) -> Result<(), String> {
        self.ensure(Mutation::EditCli {
            cli: given(&cli, "CLI")?,
            name,
            command,
            description,
        })
    }

    pub fn capabilities_delete_cli(&self, cli: String) -> Result<(), String> {
        let cli = given(&cli, "CLI")?;
        self.done(Mutation::DeleteCli { cli }).map(drop)
    }

    pub fn capabilities_new_folder(
        &self,
        kind: BridgeFolderKind,
        name: String,
    ) -> Result<String, String> {
        created(self.done(Mutation::NewFolder {
            kind: kind.mirror(),
            name,
        })?)
    }

    pub fn capabilities_rename_folder(&self, folder: String, name: String) -> Result<(), String> {
        let folder = given(&folder, "folder")?;
        self.ensure(Mutation::RenameFolder { folder, name })
    }

    pub fn capabilities_delete_folder(&self, folder: String) -> Result<(), String> {
        let folder = given(&folder, "folder")?;
        self.done(Mutation::DeleteFolder { folder }).map(drop)
    }

    pub fn capabilities_move_to_folder(
        &self,
        item: String,
        kind: BridgeFolderKind,
        folder: Option<String>,
    ) -> Result<(), String> {
        let item = match kind {
            BridgeFolderKind::Skill => FolderItem::Skill(given(&item, "skill")?),
            BridgeFolderKind::McpServer => FolderItem::Server(given(&item, "MCP server")?),
            BridgeFolderKind::Cli => FolderItem::Cli(given(&item, "CLI")?),
        };
        let folder = given(&folder, "folder")?;
        self.ensure(Mutation::MoveToFolder { item, folder })
    }

    pub fn capabilities_skip_version(&self, server: String, version: String) -> Result<(), String> {
        let CapabilityRef::Code(server) = self.item(&server)? else {
            return Err("Only an MCP server has a version to skip.".into());
        };
        self.ensure(Mutation::SkipVersion { server, version })
    }
}
