use std::collections::BTreeMap;

use liquid_core::{
    CapabilityExport, CapabilityKind, CapabilityName, CapabilityRef, CliId, FolderItem, Mutation,
    SentCapabilities, SetId,
};

use super::capabilities::{BridgeBlock, BridgeSent, BridgeSentBlock, BridgeTakenBlock};
use super::capabilities_area::{BridgeCapabilityEdit, created};
use super::replica::LiquidWorkspace;
use super::thread_tools::BridgeToolSwitch;
use crate::given::given;
use crate::message::message;
use crate::mirror::Mirror;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCapabilitySet {
    pub id: String,
    pub name: String,
    pub skill_ids: Vec<String>,
    pub server_ids: Vec<String>,
    pub tools: Vec<BridgeToolChoice>,
    pub edited: Option<BridgeCapabilityEdit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeToolMode {
    All,
    ReadOnly,
    Selected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeToolChoice {
    pub server: String,
    pub mode: BridgeToolMode,
    pub tools: Vec<BridgeToolSwitch>,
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
pub struct BridgeTakenOver {
    pub created: Vec<BridgeSentBlock>,
    pub left: Vec<BridgeSetLeft>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeForHost {
    pub leave: Vec<BridgeBlock>,
    pub sent: BridgeSent,
}

fn block((kind, name): CapabilityName) -> BridgeBlock {
    BridgeBlock {
        kind: kind.mirror(),
        name,
    }
}

fn named(block: BridgeBlock) -> CapabilityName {
    (block.kind.mirror(), block.name)
}

type Items = BTreeMap<CapabilityName, Option<String>>;

fn items(blocks: Vec<BridgeSentBlock>) -> Items {
    let blocks = blocks.into_iter();
    blocks.map(|sent| (named(sent.block), sent.id)).collect()
}

pub(super) fn sent_blocks(items: Items) -> Vec<BridgeSentBlock> {
    let items = items.into_iter();
    items
        .map(|(name, id)| BridgeSentBlock {
            block: block(name),
            id,
        })
        .collect()
}

type Taken = BTreeMap<String, CapabilityName>;

fn taken(blocks: Vec<BridgeTakenBlock>) -> Taken {
    let blocks = blocks.into_iter();
    blocks
        .map(|taken| (taken.take_over, named(taken.block)))
        .collect()
}

fn taken_blocks(taken: Taken) -> Vec<BridgeTakenBlock> {
    let taken = taken.into_iter();
    taken
        .map(|(take_over, name)| BridgeTakenBlock {
            take_over,
            block: block(name),
        })
        .collect()
}

pub(super) fn exported(export: &CapabilityExport, workspace: String) -> BridgeSent {
    let ids = [
        (CapabilityKind::Instruction, &export.instruction_ids),
        (CapabilityKind::Skill, &export.skill_ids),
        (CapabilityKind::McpServer, &export.server_ids),
    ];
    let ids = ids.into_iter().flat_map(|(kind, ids)| {
        let ids = ids.iter();
        ids.map(move |(name, id)| ((kind, name.clone()), Some(id.clone())))
    });
    let shipped =
        capability_rules::LIQUID_SKILLS.map(|name| (CapabilityKind::Skill, name.to_owned()));
    let shipped = shipped.into_iter();
    BridgeSent {
        workspace,
        blocks: sent_blocks(ids.chain(shipped.map(|name| (name, None))).collect()),
        own: Vec::new(),
        taken: taken_blocks(export.taken.clone()),
    }
}

impl LiquidWorkspace {
    pub fn capabilities_untouched(&self) -> Result<bool, String> {
        self.ask(|workspace| workspace.capabilities_untouched())
    }

    pub fn capabilities_for_host(
        &self,
        held: Vec<BridgeBlock>,
        sent: Option<BridgeSent>,
        sending: BridgeSent,
        overwritten: Vec<BridgeBlock>,
    ) -> Result<BridgeForHost, String> {
        let workspace = self.capabilities()?.area;
        let sent = sent.filter(|sent| sent.workspace == workspace);
        let read = |sent: BridgeSent| SentCapabilities {
            items: items(sent.blocks),
            own: sent.own.into_iter().collect(),
            taken: taken(sent.taken),
        };
        let sent = sent.map(read).unwrap_or_default();
        let sending = read(sending);
        let held = held.into_iter().map(named).collect();
        let overwritten = overwritten.into_iter().map(named).collect();
        let plan =
            self.ask(|space| space.capabilities_for_host(&held, &sent, &sending, &overwritten))?;
        Ok(BridgeForHost {
            leave: plan.leave.into_iter().map(block).collect(),
            sent: BridgeSent {
                workspace,
                blocks: sent_blocks(plan.sent.items),
                own: plan.sent.own.into_iter().collect(),
                taken: taken_blocks(plan.sent.taken),
            },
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

    pub fn capabilities_set_tools(
        &self,
        set_id: String,
        choice: BridgeToolChoice,
    ) -> Result<(), String> {
        let set = given(&set_id, "set")?;
        let server = given(&choice.server, "MCP server")?;
        let (_, tools) = choice.mirror();
        self.ensure(Mutation::SetTools { set, server, tools })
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
