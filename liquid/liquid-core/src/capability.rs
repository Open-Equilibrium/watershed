use automerge::{AutoCommit, ROOT, ReadDoc};
use serde::{Deserialize, Serialize};

use crate::assign::known;
use crate::capability_folder::{
    CapabilityFolder, CliEntry, FolderKind, clis, folder_in, folders, skipped_version,
};
use crate::capability_set::{CapabilitySet, default_set, sets, started};
use crate::model::{self, AREAS, KIND, NAME, PAGES, PARENT, TEXT, TITLE};
use crate::source::SOURCES;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    Actor, AreaId, BlockId, Document, Error, FolderId, Mutation, Operation, PageId, SetId,
    skill_file,
};

const EDITS_READ: usize = 256;

pub(crate) const CODES: &str = "codes";
pub(crate) const CAPABILITIES: &str = "capabilities";
pub(crate) const CAPABILITY: &str = "capability";
pub(crate) const INSTRUCTION: &str = "instruction";
pub(crate) const SKILL: &str = "skill";
pub(crate) const DESCRIPTION: &str = "description";
pub(crate) const FRONT_MATTER: &str = "front-matter";

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CapabilityRef {
    Page(PageId),
    Code(BlockId),
}

impl CapabilityRef {
    pub(crate) fn as_str(&self) -> &str {
        match self {
            Self::Page(page) => page.as_str(),
            Self::Code(code) => code.as_str(),
        }
    }

    pub(crate) fn page(&self) -> Result<&PageId, Error> {
        match self {
            Self::Page(page) => Ok(page),
            Self::Code(_) => Err(Error::WrongKind),
        }
    }

    pub(crate) fn code(&self) -> Result<&BlockId, Error> {
        match self {
            Self::Code(code) => Ok(code),
            Self::Page(_) => Err(Error::WrongKind),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpConnects {
    Command,
    Url,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityEdit {
    pub actor: Actor,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstructionEntry {
    pub page: PageId,
    pub name: String,
    pub edited: Option<CapabilityEdit>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillFile {
    pub item: CapabilityRef,
    pub path: String,
    pub edited: Option<CapabilityEdit>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillEntry {
    pub page: PageId,
    pub name: String,
    pub description: String,
    pub by_name: bool,
    pub edited: Option<CapabilityEdit>,
    pub files: Vec<SkillFile>,
    pub folder: Option<FolderId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpServerEntry {
    pub code: BlockId,
    pub name: String,
    pub edited: Option<CapabilityEdit>,
    pub folder: Option<FolderId>,
    pub skipped_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityTree {
    pub area: AreaId,
    pub instructions: Vec<InstructionEntry>,
    pub skills: Vec<SkillEntry>,
    pub mcp_servers: Vec<McpServerEntry>,
    pub sets: Vec<CapabilitySet>,
    pub default_set: Option<SetId>,
    pub clis: Vec<CliEntry>,
    pub folders: Vec<CapabilityFolder>,
    pub started: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Instruction,
    Skill,
    File,
    McpServer,
}

impl Kind {
    fn of(item: &CapabilityRef, mark: Option<&str>, nested: bool) -> Self {
        match (item, mark) {
            (CapabilityRef::Page(_), Some(INSTRUCTION)) => Self::Instruction,
            (CapabilityRef::Page(_), Some(SKILL)) => Self::Skill,
            (CapabilityRef::Code(_), _) if !nested => Self::McpServer,
            _ => Self::File,
        }
    }

    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Instruction => "instruction",
            Self::Skill => "skill",
            Self::File => "file",
            Self::McpServer => "MCP server",
        }
    }

    pub(crate) fn stored_name(self, name: &str) -> String {
        match self {
            Self::McpServer => format!("{name}.json"),
            _ => name.to_owned(),
        }
    }

    pub(crate) fn shown_name(self, stored: &str) -> &str {
        match self {
            Self::McpServer => stored.strip_suffix(".json").unwrap_or(stored),
            _ => stored,
        }
    }
}

pub(crate) struct Held {
    pub(crate) id: CapabilityRef,
    pub(crate) parent: Option<PageId>,
    pub(crate) name: String,
    pub(crate) kind: Kind,
    pub(crate) description: String,
    pub(crate) front_matter: String,
    pub(crate) folder: Option<FolderId>,
    pub(crate) skipped_version: Option<String>,
}

pub(crate) struct Content {
    pub(crate) area: AreaId,
    pub(crate) items: Vec<Held>,
}

impl Content {
    fn sorted(&self, wanted: impl Fn(&Held) -> bool) -> Vec<&Held> {
        let mut found: Vec<&Held> = self.items.iter().filter(|held| wanted(held)).collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        found
    }

    pub(crate) fn of_kind(&self, kind: Kind) -> Vec<&Held> {
        self.sorted(|held| held.kind == kind)
    }

    pub(crate) fn files(&self, skill: &PageId) -> Vec<&Held> {
        self.sorted(|held| held.parent.as_ref() == Some(skill))
    }

    pub(crate) fn find(&self, item: &CapabilityRef) -> Result<&Held, Error> {
        let mut items = self.items.iter();
        items.find(|held| held.id == *item).ok_or(Error::NotFound)
    }

    pub(crate) fn named(&self, kind: Kind, name: &str) -> Option<&CapabilityRef> {
        let name = kind.stored_name(name);
        let mut items = self.items.iter();
        items
            .find(|held| held.kind == kind && held.name == name)
            .map(|held| &held.id)
    }
}

impl<S: Store> Workspace<S> {
    pub fn capabilities_area(&mut self) -> Result<Option<AreaId>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        Ok(fixed_areas(doc).into_iter().next())
    }

    pub(crate) fn capability_content(&mut self) -> Result<Option<Content>, Error> {
        let Some(area) = self.capabilities_area()? else {
            return Ok(None);
        };
        let doc = self.doc(&Document::Area(area.clone()))?;
        let pages = model::sorted(doc, PAGES);
        let codes = model::sorted(doc, CODES);
        let live = folders(doc);
        let mut items = Vec::new();
        for (entry, code) in
            (pages.iter().map(|page| (page, false))).chain(codes.iter().map(|code| (code, true)))
        {
            let text = |key| entry.get(key).unwrap_or_default().to_string();
            let (id, name) = if code {
                let id = BlockId::stored(&entry.id);
                let content = self.doc(&Document::Code(id.clone()))?;
                let name = model::string(content, &ROOT, NAME).unwrap_or_default();
                (CapabilityRef::Code(id), name)
            } else {
                (CapabilityRef::Page(PageId::stored(&entry.id)), text(TITLE))
            };
            let parent = entry.get(PARENT).map(PageId::stored);
            items.push(Held {
                kind: Kind::of(&id, entry.get(CAPABILITY), parent.is_some()),
                description: text(DESCRIPTION),
                front_matter: text(FRONT_MATTER),
                folder: folder_in(
                    &live,
                    entry,
                    if code {
                        FolderKind::McpServer
                    } else {
                        FolderKind::Skill
                    },
                ),
                skipped_version: skipped_version(entry),
                id,
                parent,
                name,
            });
        }
        Ok(Some(Content { area, items }))
    }

    pub(crate) fn content(&mut self) -> Result<Content, Error> {
        self.capability_content()?.ok_or(Error::NotFound)
    }

    pub fn capabilities(&mut self) -> Result<Option<CapabilityTree>, Error> {
        let Some(content) = self.capability_content()? else {
            return Ok(None);
        };
        let doc = self.doc(&Document::Area(content.area.clone()))?;
        let mut tree = CapabilityTree {
            area: content.area.clone(),
            instructions: Vec::new(),
            skills: Vec::new(),
            mcp_servers: Vec::new(),
            sets: sets(doc, &content),
            default_set: default_set(doc),
            clis: clis(doc),
            folders: folders(doc),
            started: started(doc),
        };
        for held in content.of_kind(Kind::Instruction) {
            tree.instructions.push(InstructionEntry {
                page: held.id.page()?.clone(),
                name: held.name.clone(),
                edited: self.edited(&held.id)?,
            });
        }
        for held in content.of_kind(Kind::Skill) {
            let page = held.id.page()?.clone();
            let mut files = Vec::new();
            for file in content.files(&page) {
                files.push(SkillFile {
                    item: file.id.clone(),
                    path: file.name.clone(),
                    edited: self.edited(&file.id)?,
                });
            }
            tree.skills.push(SkillEntry {
                page,
                name: held.name.clone(),
                description: held.description.clone(),
                by_name: skill_file::by_name(&held.front_matter),
                edited: self.edited(&held.id)?,
                files,
                folder: held.folder.clone(),
            });
        }
        for held in content.of_kind(Kind::McpServer) {
            tree.mcp_servers.push(McpServerEntry {
                code: held.id.code()?.clone(),
                name: held.name.clone(),
                edited: self.edited(&held.id)?,
                folder: held.folder.clone(),
                skipped_version: held.skipped_version.clone(),
            });
        }
        self.date_catalog(&mut tree)?;
        Ok(Some(tree))
    }

    fn date_catalog(&mut self, tree: &mut CapabilityTree) -> Result<(), Error> {
        let document = Document::Area(tree.area.clone());
        for action in self.store.history_of(&[document], None, EDITS_READ)? {
            let Operation::Mutation(mutation) = &action.operation else {
                continue;
            };
            if let Mutation::TakeOver { sets, .. } = mutation {
                let taken =
                    |held: &&mut CapabilitySet| sets.sets.iter().any(|set| set.id == held.id);
                for held in tree.sets.iter_mut().filter(taken) {
                    held.edited.get_or_insert(CapabilityEdit {
                        actor: action.actor.clone(),
                        at: action.at,
                    });
                }
            }
            let edited = match mutation {
                Mutation::CreateSet { id: set, .. }
                | Mutation::RenameSet { set, .. }
                | Mutation::SwitchSetEntry { set, .. }
                | Mutation::SetTools { set, .. } => {
                    let mut sets = tree.sets.iter_mut();
                    sets.find(|held| held.id == *set)
                        .map(|held| &mut held.edited)
                }
                Mutation::NewCli { id: cli, .. } | Mutation::EditCli { cli, .. } => {
                    let mut clis = tree.clis.iter_mut();
                    clis.find(|held| held.id == *cli)
                        .map(|held| &mut held.edited)
                }
                _ => None,
            };
            if let Some(edited) = edited {
                edited.get_or_insert(CapabilityEdit {
                    actor: action.actor,
                    at: action.at,
                });
            }
        }
        Ok(())
    }

    pub fn capability_item(&mut self, id: &str) -> Result<CapabilityRef, Error> {
        let mut items = self.content()?.items.into_iter();
        items
            .find(|held| held.id.as_str() == id)
            .map(|held| held.id)
            .ok_or(Error::NotFound)
    }

    fn edited(&mut self, item: &CapabilityRef) -> Result<Option<CapabilityEdit>, Error> {
        let document = match item {
            CapabilityRef::Page(page) => Document::Page(page.clone()),
            CapabilityRef::Code(code) => Document::Code(code.clone()),
        };
        let newest = self.store.history_of(&[document], None, 1)?.into_iter();
        let edit = |action: crate::Action| CapabilityEdit {
            actor: action.actor,
            at: action.at,
        };
        Ok(newest.map(edit).next())
    }

    pub fn code_text(&mut self, code: &BlockId) -> Result<String, Error> {
        self.content()?.find(&CapabilityRef::Code(code.clone()))?;
        self.stored_code_text(code)
    }

    pub(crate) fn stored_code_text(&mut self, code: &BlockId) -> Result<String, Error> {
        let doc = self.doc(&Document::Code(code.clone()))?;
        let text = model::child(doc, &ROOT, TEXT).ok_or(Error::NotFound)?;
        Ok(doc.text(&text)?)
    }

    pub(crate) fn is_capability(&mut self, item: &CapabilityRef) -> Result<bool, Error> {
        let area = self.capabilities_area()?.ok_or(Error::NotFound)?;
        let doc = self.doc(&Document::Area(area))?;
        let map = match item {
            CapabilityRef::Page(_) => PAGES,
            CapabilityRef::Code(_) => CODES,
        };
        Ok(model::live(doc, map, item.as_str()).is_some())
    }

    pub(crate) fn capability_label(
        &mut self,
        item: &CapabilityRef,
    ) -> Result<Option<(Kind, String)>, Error> {
        let Some(area) = self.capabilities_area()? else {
            return Ok(None);
        };
        let doc = self.doc(&Document::Area(area))?;
        let map = match item {
            CapabilityRef::Page(_) => PAGES,
            CapabilityRef::Code(_) => CODES,
        };
        let entry = model::child(doc, &ROOT, map)
            .and_then(|items| model::child(doc, &items, item.as_str()));
        let Some(entry) = entry else {
            return Ok(None);
        };
        let mark = model::string(doc, &entry, CAPABILITY);
        let nested = model::string(doc, &entry, PARENT).is_some();
        let kind = Kind::of(item, mark.as_deref(), nested);
        let name = match item {
            CapabilityRef::Page(_) => model::string(doc, &entry, TITLE),
            CapabilityRef::Code(code) => match self.doc(&Document::Code(code.clone())) {
                Ok(content) => model::string(content, &ROOT, NAME),
                Err(Error::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            },
        };
        Ok(Some((kind, name.unwrap_or_default())))
    }

    pub(crate) fn refuse_fixed(&mut self, mutation: &Mutation) -> Result<(), Error> {
        let Some(fixed) = self.capabilities_area()? else {
            return Ok(());
        };
        let refused = match mutation {
            Mutation::RenameArea { area, .. }
            | Mutation::CreatePage { area, .. }
            | Mutation::CreatePageFrom { area, .. }
            | Mutation::ImportMarkdown { area, .. }
            | Mutation::CreateTable { area, .. }
            | Mutation::EditTemplate { area, .. }
            | Mutation::AddSource { area, .. }
            | Mutation::AddRepositories { area, .. }
            | Mutation::ImportTables {
                place: Some(crate::ImportPlace::Area { area, .. }),
                ..
            } => *area == fixed,
            Mutation::RenamePage { page, .. }
            | Mutation::DeletePage { page }
            | Mutation::MovePage { page, .. }
            | Mutation::DuplicatePage { page, .. }
            | Mutation::ProtectPage { page, .. } => known(self.area_of(page))? == Some(fixed),
            _ => false,
        };
        if refused {
            Err(Error::NotAllowed)
        } else {
            Ok(())
        }
    }

    pub(crate) fn touches_capabilities(&mut self, documents: &[Document]) -> bool {
        let Ok(Some(fixed)) = self.capabilities_area() else {
            return false;
        };
        let Ok(doc) = self.doc(&Document::Area(fixed.clone())) else {
            return false;
        };
        let pages = model::child(doc, &ROOT, PAGES);
        if documents.iter().any(|document| match document {
            Document::Area(area) => *area == fixed,
            Document::Code(_) => true,
            Document::Page(page) => pages
                .as_ref()
                .is_some_and(|map| model::child(doc, map, page.as_str()).is_some()),
            _ => false,
        }) {
            return true;
        }
        let mut sources = Vec::new();
        let mut areas = Vec::new();
        for document in documents {
            match document {
                Document::Source(source) => sources.push(source.clone()),
                Document::Area(area) if self.holds_sources(area) => areas.push(area.clone()),
                _ => {}
            }
        }
        if sources.is_empty() && areas.is_empty() {
            return false;
        }
        let Ok(linked) = self.capability_sources() else {
            return true;
        };
        linked.iter().any(|source| {
            sources.contains(source)
                || self
                    .area_holding_source(source)
                    .is_ok_and(|area| areas.contains(&area))
        })
    }

    fn holds_sources(&mut self, area: &AreaId) -> bool {
        self.doc(&Document::Area(area.clone()))
            .ok()
            .and_then(|doc| model::child(doc, &ROOT, SOURCES).map(|map| doc.length(&map) > 0))
            .unwrap_or(false)
    }
}

pub(crate) fn fixed_areas(doc: &AutoCommit) -> Vec<AreaId> {
    model::sorted(doc, AREAS)
        .into_iter()
        .filter(|entry| entry.get(KIND) == Some(CAPABILITIES))
        .map(|entry| AreaId::stored(&entry.id))
        .collect()
}
