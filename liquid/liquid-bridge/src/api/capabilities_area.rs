use std::collections::BTreeMap;

use liquid_core::{
    Actor, Applied, CapabilityFolder, CapabilityRef, CapabilityVersions, Created, Error,
    McpConnects, Mutation, PageId, TakenOver, Workspace,
};
use meta_harness_core::{McpServer, fixed_version};

use super::capabilities::{
    BridgeBlockReport, BridgeBlockState, BridgeCapabilities, BridgeCapabilityText, BridgeSentBlock,
    BridgeSkill,
};
use super::capability_sets::{
    BridgeCapabilitySet, BridgeCliEntry, BridgeTakenOver, exported, sent_blocks,
};
use super::handoff::BridgeConfigKind;
use super::history::BridgeActor;
use super::replica::LiquidWorkspace;
use super::skills::{is_ours, liq_path, skills};
use crate::given::{given, known};
use crate::host_sets::{host_sets, left_out, taken_sets};
use crate::message::message;
use crate::mirror::Mirror;
use crate::replica_store::Replica;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeCapabilityKind {
    Instruction,
    Skill,
    SkillPage,
    SkillCode,
    McpServer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCapabilityEdit {
    pub actor: BridgeActor,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCapabilityEntry {
    pub id: String,
    pub kind: BridgeCapabilityKind,
    pub name: String,
    pub edited: Option<BridgeCapabilityEdit>,
    pub folder: Option<String>,
    pub skipped_version: Option<String>,
    pub fixed_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSkillEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub by_name: bool,
    pub edited: Option<BridgeCapabilityEdit>,
    pub files: Vec<BridgeCapabilityEntry>,
    pub folder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCodeReview {
    pub code: String,
    pub action: String,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCapabilityTree {
    pub area: String,
    pub instructions: Vec<BridgeCapabilityEntry>,
    pub skills: Vec<BridgeSkillEntry>,
    pub mcp_servers: Vec<BridgeCapabilityEntry>,
    pub liquid_skills: Vec<BridgeSkill>,
    pub sets: Vec<BridgeCapabilitySet>,
    pub default_set: Option<String>,
    pub clis: Vec<BridgeCliEntry>,
    pub folders: Vec<CapabilityFolder>,
    pub github_links: Vec<String>,
    pub started: bool,
}

fn liquid_skills() -> Result<Vec<BridgeSkill>, String> {
    let mut found = skills(&liq_path()?);
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

fn not_ours(name: &str) -> Result<(), String> {
    if is_ours(name) {
        Err(format!("{name} is Liquid's own skill."))
    } else {
        Ok(())
    }
}

pub(super) fn created(applied: Applied) -> Result<String, String> {
    match applied.created {
        Some(Created::Page(page)) => Ok(page.mirror()),
        Some(Created::Code(code)) => Ok(code.mirror()),
        Some(Created::Set(set)) => Ok(set.mirror()),
        Some(Created::Cli(cli)) => Ok(cli.mirror()),
        Some(Created::Folder(folder)) => Ok(folder.mirror()),
        _ => Err("nothing was created".into()),
    }
}

fn texts(items: Vec<BridgeCapabilityText>) -> BTreeMap<String, Option<String>> {
    items
        .into_iter()
        .map(|item| (item.name, Some(item.text)))
        .collect()
}

fn host_skills(skills: Vec<BridgeSkill>) -> BTreeMap<String, Option<BTreeMap<String, String>>> {
    let theirs = skills.into_iter().filter(|skill| !is_ours(&skill.name));
    theirs
        .map(|skill| (skill.name, Some(skill.files.mirror())))
        .collect()
}

fn new_page(id: Option<String>) -> Result<Option<PageId>, String> {
    let page = |id: String| known(&id, "page is no identity");
    id.map(page).transpose()
}

impl LiquidWorkspace {
    fn capabilities_missing(&self) -> Result<bool, String> {
        self.ask(|workspace| Ok(workspace.capabilities_area()?.is_none()))
    }

    pub fn capabilities(&self) -> Result<BridgeCapabilityTree, String> {
        if self.capabilities_missing()? {
            let created = self.done(Mutation::CreateCapabilities { id: None });
            if let Err(error) = created
                && self.capabilities_missing()?
            {
                return Err(error);
            }
        }
        let (tree, github_links, texts) = self.ask(|workspace| {
            let Some(tree) = workspace.capabilities()? else {
                return Err(Error::Refused("Capabilities are missing".into()));
            };
            let files = tree.skills.iter().flat_map(|skill| {
                let pages = skill.files.iter().filter_map(|file| match &file.item {
                    CapabilityRef::Page(page) => Some(page),
                    CapabilityRef::Code(_) => None,
                });
                std::iter::once(&skill.page).chain(pages)
            });
            let mut linked = Vec::new();
            for page in tree
                .instructions
                .iter()
                .map(|found| &found.page)
                .chain(files)
            {
                if workspace.capability_github_links(page)? {
                    linked.push(page.clone());
                }
            }
            let servers = tree.mcp_servers.iter();
            let texts: Result<Vec<_>, Error> = servers
                .map(|server| workspace.code_text(&server.code))
                .collect();
            Ok((tree, linked, texts?))
        })?;
        let mut mcp_servers: Vec<BridgeCapabilityEntry> = tree.mcp_servers.mirror();
        for (server, text) in mcp_servers.iter_mut().zip(texts) {
            let held = serde_json::from_str::<McpServer>(&text).ok();
            server.fixed_version = held.as_ref().and_then(fixed_version);
        }
        Ok(BridgeCapabilityTree {
            area: tree.area.mirror(),
            instructions: tree.instructions.mirror(),
            skills: tree.skills.mirror(),
            mcp_servers,
            liquid_skills: liquid_skills()?,
            sets: tree.sets.mirror(),
            default_set: tree.default_set.mirror(),
            clis: tree.clis.mirror(),
            folders: tree.folders.mirror(),
            github_links: github_links.mirror(),
            started: tree.started,
        })
    }

    pub fn capabilities_new_instruction(&self, id: Option<String>) -> Result<String, String> {
        let id = new_page(id)?;
        created(self.done(Mutation::NewInstruction { id })?)
    }

    pub fn capabilities_new_skill(
        &self,
        name: String,
        description: String,
        by_name: bool,
        id: Option<String>,
    ) -> Result<String, String> {
        not_ours(&name)?;
        created(self.done(Mutation::NewSkill {
            name,
            description,
            by_name,
            id: new_page(id)?,
        })?)
    }

    pub fn capabilities_add_skill_file(
        &self,
        skill: String,
        path: String,
        id: Option<String>,
    ) -> Result<String, String> {
        let skill = given(&skill, "skill")?;
        let is_page = path.to_ascii_lowercase().ends_with(".md");
        let (page, code) = match id {
            Some(id) if is_page => (Some(given(&id, "page")?), None),
            Some(id) => (None, Some(given(&id, "file")?)),
            None => (None, None),
        };
        created(self.done(Mutation::AddSkillFile {
            skill,
            path,
            page,
            code,
        })?)
    }

    pub fn capabilities_new_mcp_server(
        &self,
        name: String,
        url: bool,
        id: Option<String>,
    ) -> Result<String, String> {
        let id = given(&id, "file")?;
        let connects = if url {
            McpConnects::Url
        } else {
            McpConnects::Command
        };
        created(self.done(Mutation::NewMcpServer { name, connects, id })?)
    }

    pub fn capabilities_rename(&self, item: String, name: String) -> Result<(), String> {
        let item = self.item(&item)?;
        if self.is_skill(&item)? {
            not_ours(&name)?;
        }
        self.ensure(Mutation::RenameCapability { item, name })
    }

    pub fn capabilities_delete(&self, item: String) -> Result<(), String> {
        let item = self.item(&item)?;
        self.done(Mutation::DeleteCapability { item }).map(drop)
    }

    pub fn capabilities_code_text(&self, code: String) -> Result<String, String> {
        let code = given(&code, "file")?;
        self.ask(|workspace| workspace.code_text(&code))
    }

    pub fn capabilities_set_code_text(
        &self,
        code: String,
        text: String,
        based_on: Option<String>,
    ) -> Result<(), String> {
        let code = given(&code, "file")?;
        self.ensure(Mutation::SetCodeText {
            code,
            text,
            based_on,
        })
    }

    pub fn capabilities_code_reviews(&self) -> Result<Vec<BridgeCodeReview>, String> {
        self.ask(|workspace| workspace.code_reviews())
            .map(Mirror::mirror)
    }

    pub fn capabilities_set_description(
        &self,
        skill: String,
        description: String,
    ) -> Result<(), String> {
        let skill = given(&skill, "skill")?;
        self.ensure(Mutation::SetSkillDescription { skill, description })
    }

    pub fn capabilities_set_by_name(&self, skill: String, by_name: bool) -> Result<(), String> {
        let skill = given(&skill, "skill")?;
        self.ensure(Mutation::SetSkillByName { skill, by_name })
    }

    pub fn capabilities_export(&self) -> Result<BridgeCapabilities, String> {
        let (area, export) = self.ask(|workspace| {
            Ok((
                workspace.capabilities_area()?,
                workspace.export_capabilities()?,
            ))
        })?;
        let sent = area.map(|area| exported(&export, area.to_string()));
        let sets = host_sets(&export);
        let mut skills: Vec<BridgeSkill> = export.skills.mirror();
        skills.extend(liquid_skills()?);
        skills.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(BridgeCapabilities {
            instructions: export.instructions.mirror(),
            skills,
            mcp_servers: export.mcp_servers.mirror(),
            sets: Some(sets),
            sent,
        })
    }

    pub fn capabilities_take_over(
        &self,
        host: String,
        shown: BridgeCapabilities,
        found: Vec<BridgeBlockReport>,
    ) -> Result<(), String> {
        let shown = CapabilityVersions {
            instructions: texts(shown.instructions),
            skills: host_skills(shown.skills),
            mcp_servers: texts(shown.mcp_servers),
        };
        let mut theirs = CapabilityVersions::default();
        for block in found {
            if block.state != BridgeBlockState::Differs {
                return Err("Only a host version that differs can be imported.".into());
            }
            match block.kind {
                BridgeConfigKind::Instruction => {
                    theirs.instructions.insert(block.name, block.host_text);
                }
                BridgeConfigKind::Skill => {
                    not_ours(&block.name)?;
                    theirs.skills.insert(block.name, block.host_files.mirror());
                }
                BridgeConfigKind::McpServer => {
                    theirs.mcp_servers.insert(block.name, block.host_text);
                }
            }
        }
        let take = |workspace: &mut Workspace<Replica>, owner: &Actor| {
            workspace.take_changed(owner.clone(), host, &shown, theirs)
        };
        match self.change(take) {
            Ok(_) | Err(Error::NoChange) => Ok(()),
            Err(error) => Err(message(error)),
        }
    }

    pub fn capabilities_import(
        &self,
        host: String,
        desired: BridgeCapabilities,
    ) -> Result<BridgeTakenOver, String> {
        self.capabilities()?;
        let skills = host_skills(desired.skills);
        let mcp_servers = texts(desired.mcp_servers);
        let sets = desired.sets.as_ref().map(taken_sets).unwrap_or_default();
        let left = desired
            .sets
            .map(|held| left_out(held, &sets, &skills, &mcp_servers))
            .unwrap_or_default();
        let instructions = texts(desired.instructions);
        let created = self.taken_over(|workspace, owner| {
            workspace.take_all(owner, host, instructions, (skills, mcp_servers), sets)
        })?;
        Ok(BridgeTakenOver { created, left })
    }

    pub fn capabilities_add_sets(
        &self,
        host: String,
        desired: BridgeCapabilities,
    ) -> Result<BridgeTakenOver, String> {
        let Some(mut held) = desired.sets else {
            return Ok(BridgeTakenOver {
                created: Vec::new(),
                left: Vec::new(),
            });
        };
        let ids = held.sets.iter().map(|set| set.id.clone()).collect();
        let unknown = self.capabilities_unknown_sets(ids)?;
        held.sets.retain(|set| unknown.contains(&set.id));
        let sets = taken_sets(&held);
        let items = (host_skills(desired.skills), texts(desired.mcp_servers));
        let created = self
            .taken_over(|workspace, owner| workspace.add_sets(owner, host, items, sets.clone()))?;
        let tree = self.ask(|workspace| workspace.capabilities())?;
        let (skills, servers) = tree
            .map(|tree| (tree.skills, tree.mcp_servers))
            .unwrap_or_default();
        let skills = skills.into_iter().map(|skill| (skill.name, ())).collect();
        let servers = servers.into_iter().map(|server| {
            let name = server.name.strip_suffix(".json").unwrap_or(&server.name);
            (name.to_owned(), ())
        });
        let left = left_out(held, &sets, &skills, &servers.collect());
        Ok(BridgeTakenOver { created, left })
    }

    fn taken_over(
        &self,
        take: impl FnOnce(&mut Workspace<Replica>, Actor) -> Result<TakenOver, Error>,
    ) -> Result<Vec<BridgeSentBlock>, String> {
        let mut created = BTreeMap::new();
        let taken = self.change(|workspace, owner| {
            let taken = take(workspace, owner.clone())?;
            created = taken.created;
            Ok(taken.applied)
        });
        match taken {
            Ok(_) | Err(Error::NoChange) => {}
            Err(error) => return Err(message(error)),
        }
        let created = created.into_iter().map(|(name, id)| (name, Some(id)));
        Ok(sent_blocks(created.collect()))
    }

    pub fn capabilities_start_empty(&self) -> Result<(), String> {
        self.ensure(Mutation::StartCapabilities)
    }

    pub(super) fn item(&self, item: &str) -> Result<CapabilityRef, String> {
        self.ask(|workspace| workspace.capability_item(item))
    }

    fn is_skill(&self, item: &CapabilityRef) -> Result<bool, String> {
        let CapabilityRef::Page(page) = item else {
            return Ok(false);
        };
        let tree = self.ask(|workspace| workspace.capabilities())?;
        Ok(tree.is_some_and(|tree| tree.skills.iter().any(|skill| skill.page == *page)))
    }
}
