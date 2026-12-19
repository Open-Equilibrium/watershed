use std::collections::BTreeMap;

use liquid_core::{
    BlockId, CapabilityEdit, CapabilityRef, CapabilitySet, Error, McpConnects, Mutation, PageId,
};
use meta_harness_core::Change;

use super::capabilities::{
    BridgeBlockReport, BridgeCapabilities, BridgeCapabilityText, BridgeSkill,
};
use super::handoff::BridgeConfigKind;
use super::history::BridgeActor;
use super::replica::LiquidWorkspace;
use super::skills::{is_ours, liq_path, skills};
use super::workspace::{id, message};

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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSkillEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub edited: Option<BridgeCapabilityEdit>,
    pub files: Vec<BridgeCapabilityEntry>,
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
}

fn edit(edited: Option<CapabilityEdit>) -> Option<BridgeCapabilityEdit> {
    edited.map(|edited| BridgeCapabilityEdit {
        actor: BridgeActor::of(&edited.actor),
        at: edited.at,
    })
}

fn liquid_skills() -> Result<Vec<BridgeSkill>, String> {
    let mut found: Vec<BridgeSkill> = skills(&liq_path()?)
        .into_iter()
        .filter_map(|change| match change {
            Change::Skill {
                name,
                files: Some(files),
            } => Some(BridgeSkill {
                name,
                files: texts(files),
            }),
            _ => None,
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

fn texts(files: BTreeMap<String, String>) -> Vec<BridgeCapabilityText> {
    files
        .into_iter()
        .map(|(name, text)| BridgeCapabilityText { name, text })
        .collect()
}

fn not_ours(name: &str) -> Result<(), String> {
    if is_ours(name) {
        Err(format!("{name} is Liquid's own skill."))
    } else {
        Ok(())
    }
}

fn created(applied: super::workspace::BridgeApplied) -> Result<String, String> {
    applied
        .page
        .or(applied.block)
        .ok_or_else(|| "nothing was created".to_string())
}

fn nothing(mutation: &Mutation) -> bool {
    matches!(mutation, Mutation::TakeOver { instructions, skills, mcp_servers, .. }
        if instructions.is_empty() && skills.is_empty() && mcp_servers.is_empty())
}

impl LiquidWorkspace {
    pub fn capabilities(&self) -> Result<BridgeCapabilityTree, String> {
        let missing = self
            .state()?
            .workspace
            .capabilities_area()
            .map_err(message)?
            .is_none();
        if missing {
            self.apply_core(Mutation::CreateCapabilities { id: None })?;
        }
        let tree = self
            .state()?
            .workspace
            .capabilities()
            .map_err(message)?
            .ok_or("Capabilities are missing")?;
        let entry = |id: String, kind, name: String, edited| BridgeCapabilityEntry {
            id,
            kind,
            name,
            edited: edit(edited),
        };
        Ok(BridgeCapabilityTree {
            area: tree.area.to_string(),
            instructions: tree
                .instructions
                .into_iter()
                .map(|found| {
                    entry(
                        found.page.to_string(),
                        BridgeCapabilityKind::Instruction,
                        found.name,
                        found.edited,
                    )
                })
                .collect(),
            skills: tree
                .skills
                .into_iter()
                .map(|skill| BridgeSkillEntry {
                    id: skill.page.to_string(),
                    name: skill.name,
                    description: skill.description,
                    edited: edit(skill.edited),
                    files: skill
                        .files
                        .into_iter()
                        .map(|file| {
                            let (id, kind) = match file.item {
                                CapabilityRef::Page(page) => {
                                    (page.to_string(), BridgeCapabilityKind::SkillPage)
                                }
                                CapabilityRef::Code(code) => {
                                    (code.to_string(), BridgeCapabilityKind::SkillCode)
                                }
                            };
                            entry(id, kind, file.path, file.edited)
                        })
                        .collect(),
                })
                .collect(),
            mcp_servers: tree
                .mcp_servers
                .into_iter()
                .map(|found| {
                    entry(
                        found.code.to_string(),
                        BridgeCapabilityKind::McpServer,
                        found.name,
                        found.edited,
                    )
                })
                .collect(),
            liquid_skills: liquid_skills()?,
        })
    }

    pub fn capabilities_new_instruction(&self, id: Option<String>) -> Result<String, String> {
        let id = id
            .map(|id| PageId::parse(&id).ok_or("page is no identity"))
            .transpose()?;
        created(self.apply_core(Mutation::NewInstruction { id })?)
    }

    pub fn capabilities_new_skill(
        &self,
        name: String,
        description: String,
        id: Option<String>,
    ) -> Result<String, String> {
        not_ours(&name)?;
        let id = id
            .map(|id| PageId::parse(&id).ok_or("page is no identity"))
            .transpose()?;
        created(self.apply_core(Mutation::NewSkill {
            name,
            description,
            id,
        })?)
    }

    pub fn capabilities_add_skill_file(
        &self,
        skill: String,
        path: String,
        id: Option<String>,
    ) -> Result<String, String> {
        let skill = id_of(&skill, PageId::parse, "skill")?;
        let (page, code) = match &id {
            Some(id) if path.to_ascii_lowercase().ends_with(".md") => {
                (Some(id_of(id, PageId::parse, "page")?), None)
            }
            Some(id) => (None, Some(id_of(id, BlockId::parse, "file")?)),
            None => (None, None),
        };
        created(self.apply_core(Mutation::AddSkillFile {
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
        let id = id
            .map(|id| id_of(&id, BlockId::parse, "file"))
            .transpose()?;
        let connects = if url {
            McpConnects::Url
        } else {
            McpConnects::Command
        };
        created(self.apply_core(Mutation::NewMcpServer { name, connects, id })?)
    }

    pub fn capabilities_rename(&self, item: String, name: String) -> Result<(), String> {
        let item = self.item(&item)?;
        not_ours(&name)?;
        self.apply_core(Mutation::RenameCapability { item, name })
            .map(|_| ())
    }

    pub fn capabilities_delete(&self, item: String) -> Result<(), String> {
        let item = self.item(&item)?;
        self.apply_core(Mutation::DeleteCapability { item })
            .map(|_| ())
    }

    pub fn capabilities_code_text(&self, code: String) -> Result<String, String> {
        let code = id_of(&code, BlockId::parse, "file")?;
        self.state()?.workspace.code_text(&code).map_err(message)
    }

    pub fn capabilities_set_code_text(&self, code: String, text: String) -> Result<(), String> {
        let code = id_of(&code, BlockId::parse, "file")?;
        match self.apply_core(Mutation::SetCodeText { code, text }) {
            Ok(_) => Ok(()),
            Err(error) if error == message(Error::NoChange) => Ok(()),
            Err(error) => Err(error),
        }
    }

    pub fn capabilities_code_reviews(&self) -> Result<Vec<BridgeCodeReview>, String> {
        let found = self.state()?.workspace.code_reviews().map_err(message)?;
        Ok(found
            .into_iter()
            .map(|review| BridgeCodeReview {
                code: review.code.to_string(),
                action: review.action.to_string(),
                line: review.line,
            })
            .collect())
    }

    pub fn capabilities_set_description(
        &self,
        skill: String,
        description: String,
    ) -> Result<(), String> {
        let skill = id_of(&skill, PageId::parse, "skill")?;
        self.apply_core(Mutation::SetSkillDescription { skill, description })
            .map(|_| ())
    }

    pub fn capabilities_export(&self) -> Result<BridgeCapabilities, String> {
        let set: CapabilitySet = self
            .state()?
            .workspace
            .export_capabilities()
            .map_err(message)?;
        let mut skills: Vec<BridgeSkill> = set
            .skills
            .into_iter()
            .map(|(name, files)| BridgeSkill {
                name,
                files: texts(files),
            })
            .chain(liquid_skills()?)
            .collect();
        skills.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(BridgeCapabilities {
            instructions: texts(set.instructions),
            skills,
            mcp_servers: texts(set.mcp_servers),
        })
    }

    pub fn capabilities_take_over(
        &self,
        host: String,
        block: BridgeBlockReport,
    ) -> Result<(), String> {
        let (mut instructions, mut skills, mut mcp_servers) =
            (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        match block.kind {
            BridgeConfigKind::Instruction => {
                instructions.insert(block.name, block.host_text);
            }
            BridgeConfigKind::Skill => {
                not_ours(&block.name)?;
                let files = block.host_files.map(|files| {
                    files
                        .into_iter()
                        .map(|file| (file.name, file.text))
                        .collect()
                });
                skills.insert(block.name, files);
            }
            BridgeConfigKind::McpServer => {
                mcp_servers.insert(block.name, block.host_text);
            }
        }
        let take = Mutation::TakeOver {
            host,
            instructions,
            skills,
            mcp_servers,
        };
        self.apply_core(take).map(|_| ())
    }

    pub fn capabilities_import(
        &self,
        host: String,
        desired: BridgeCapabilities,
    ) -> Result<(), String> {
        let tree = self.capabilities()?;
        if !(tree.instructions.is_empty() && tree.skills.is_empty() && tree.mcp_servers.is_empty())
        {
            return Err("Capabilities already hold instructions, skills or MCP servers.".into());
        }
        let take = Mutation::TakeOver {
            host,
            instructions: desired
                .instructions
                .into_iter()
                .map(|item| (item.name, Some(item.text)))
                .collect(),
            skills: desired
                .skills
                .into_iter()
                .filter(|skill| !is_ours(&skill.name))
                .map(|skill| {
                    let files = skill.files.into_iter().map(|file| (file.name, file.text));
                    (skill.name, Some(files.collect()))
                })
                .collect(),
            mcp_servers: desired
                .mcp_servers
                .into_iter()
                .map(|item| (item.name, Some(item.text)))
                .collect(),
        };
        if nothing(&take) {
            return Ok(());
        }
        self.apply_core(take).map(|_| ())
    }

    fn item(&self, item: &str) -> Result<CapabilityRef, String> {
        self.state()?
            .workspace
            .capability_item(item)
            .map_err(message)
    }
}

fn id_of<T>(text: &str, parse: fn(&str) -> Option<T>, what: &str) -> Result<T, String> {
    id(&Some(text.to_string()), parse, what)
}
