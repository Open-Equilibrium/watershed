use std::collections::BTreeSet;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjType, ROOT, ReadDoc};
use serde::{Deserialize, Serialize};

use crate::model::{self, AREAS, KIND, NAME, PAGES, PARENT, SORT, TEXT, TITLE};
use crate::source::SOURCES;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::{
    Actor, AreaId, BlockId, Changed, Created, Document, Error, Mutation, PageId, mcp_value,
};

pub(crate) const CODES: &str = "codes";
const CAPABILITIES: &str = "capabilities";
const CAPABILITY: &str = "capability";
const INSTRUCTION: &str = "instruction";
const SKILL: &str = "skill";
pub(crate) const DESCRIPTION: &str = "description";
pub(crate) const FRONT_MATTER: &str = "front-matter";
pub(crate) const SKILL_FILE: &str = "SKILL.md";
const UNTITLED: &str = "Untitled";
const MAX_NAME: usize = 64;
pub(crate) const MAX_TEXT: usize = 256 * 1024;
const MAX_ENTRIES: usize = 256;
const MAX_PATH: usize = 255;
const MAX_DESCRIPTION: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CapabilityRef {
    Page(PageId),
    Code(BlockId),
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
    pub edited: Option<CapabilityEdit>,
    pub files: Vec<SkillFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpServerEntry {
    pub code: BlockId,
    pub name: String,
    pub edited: Option<CapabilityEdit>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityTree {
    pub area: AreaId,
    pub instructions: Vec<InstructionEntry>,
    pub skills: Vec<SkillEntry>,
    pub mcp_servers: Vec<McpServerEntry>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Instruction,
    Skill,
    File,
    McpServer,
}

impl Kind {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Instruction => "instruction",
            Self::Skill => "skill",
            Self::File => "file",
            Self::McpServer => "MCP server",
        }
    }
}

pub(crate) struct Page {
    pub(crate) id: PageId,
    pub(crate) parent: Option<PageId>,
    pub(crate) title: String,
    pub(crate) kind: Option<String>,
    pub(crate) description: String,
    pub(crate) front_matter: String,
}

pub(crate) struct Code {
    pub(crate) id: BlockId,
    pub(crate) parent: Option<PageId>,
    pub(crate) name: String,
}

pub(crate) struct Content {
    pub(crate) area: AreaId,
    pub(crate) pages: Vec<Page>,
    pub(crate) codes: Vec<Code>,
}

impl Content {
    pub(crate) fn instructions(&self) -> Vec<&Page> {
        let mut found: Vec<&Page> = self
            .pages
            .iter()
            .filter(|page| page.kind.as_deref() == Some(INSTRUCTION))
            .collect();
        found.sort_by(|a, b| a.title.cmp(&b.title));
        found
    }

    pub(crate) fn skills(&self) -> Vec<&Page> {
        let mut found: Vec<&Page> = self
            .pages
            .iter()
            .filter(|page| page.kind.as_deref() == Some(SKILL))
            .collect();
        found.sort_by(|a, b| a.title.cmp(&b.title));
        found
    }

    pub(crate) fn files(&self, skill: &PageId) -> Vec<(CapabilityRef, &str)> {
        let pages = self
            .pages
            .iter()
            .filter(|page| page.parent.as_ref() == Some(skill))
            .map(|page| (CapabilityRef::Page(page.id.clone()), page.title.as_str()));
        let codes = self
            .codes
            .iter()
            .filter(|code| code.parent.as_ref() == Some(skill))
            .map(|code| (CapabilityRef::Code(code.id.clone()), code.name.as_str()));
        let mut files: Vec<_> = pages.chain(codes).collect();
        files.sort_by(|a, b| a.1.cmp(b.1));
        files
    }

    pub(crate) fn mcp_servers(&self) -> Vec<&Code> {
        let mut found: Vec<&Code> = self
            .codes
            .iter()
            .filter(|code| code.parent.is_none())
            .collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        found
    }

    fn page(&self, id: &PageId) -> Option<&Page> {
        self.pages.iter().find(|page| page.id == *id)
    }

    fn code(&self, id: &BlockId) -> Option<&Code> {
        self.codes.iter().find(|code| code.id == *id)
    }

    fn kind(&self, item: &CapabilityRef) -> Option<Kind> {
        match item {
            CapabilityRef::Page(id) => {
                let page = self.page(id)?;
                Some(page_kind(page.kind.as_deref()))
            }
            CapabilityRef::Code(id) => Some(match self.code(id)?.parent {
                Some(_) => Kind::File,
                None => Kind::McpServer,
            }),
        }
    }

    pub(crate) fn skill_named(&self, name: &str) -> Option<&Page> {
        self.skills().into_iter().find(|page| page.title == name)
    }

    pub(crate) fn instruction_named(&self, name: &str) -> Option<&Page> {
        self.instructions()
            .into_iter()
            .find(|page| page.title == name)
    }

    pub(crate) fn mcp_named(&self, name: &str) -> Option<&Code> {
        let file = format!("{name}.json");
        self.mcp_servers()
            .into_iter()
            .find(|code| code.name == file)
    }

    fn taken(&self, kind: Kind, name: &str, except: Option<&CapabilityRef>) -> bool {
        let other = |item: CapabilityRef| except != Some(&item);
        match kind {
            Kind::Instruction => self
                .instructions()
                .iter()
                .any(|page| page.title == name && other(CapabilityRef::Page(page.id.clone()))),
            Kind::Skill => self
                .skills()
                .iter()
                .any(|page| page.title == name && other(CapabilityRef::Page(page.id.clone()))),
            Kind::McpServer => self
                .mcp_servers()
                .iter()
                .any(|code| code.name == name && other(CapabilityRef::Code(code.id.clone()))),
            Kind::File => false,
        }
    }
}

fn refused(text: &str) -> Error {
    Error::Refused(text.into())
}

pub(crate) fn check_instruction(name: &str) -> Result<(), Error> {
    let fine = !name.is_empty()
        && name.len() <= MAX_NAME
        && name.trim() == name
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_ ".contains(&b));
    if fine {
        Ok(())
    } else {
        Err(refused(
            "An instruction's name is 1 to 64 letters, digits, spaces, - or _.",
        ))
    }
}

pub(crate) fn check_skill(name: &str) -> Result<(), Error> {
    let fine = !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if fine {
        Ok(())
    } else {
        Err(refused(
            "A skill's name is 1 to 64 lowercase letters, digits or hyphens.",
        ))
    }
}

pub(crate) fn check_host_name(name: &str) -> Result<(), Error> {
    let fine = !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if fine {
        Ok(())
    } else {
        Err(refused("A name is 1 to 64 letters, digits, - or _."))
    }
}

pub(crate) fn check_description(text: &str) -> Result<(), Error> {
    if text.chars().count() > MAX_DESCRIPTION || text.contains(['\n', '\r', '\0']) {
        Err(refused(
            "A skill's description is one line of at most 1024 characters.",
        ))
    } else {
        Ok(())
    }
}

fn page_kind(kind: Option<&str>) -> Kind {
    match kind {
        Some(INSTRUCTION) => Kind::Instruction,
        Some(SKILL) => Kind::Skill,
        _ => Kind::File,
    }
}

pub(crate) fn check_text(text: &str) -> Result<(), Error> {
    if text.len() > MAX_TEXT || text.contains('\0') {
        Err(Error::TooLarge)
    } else {
        Ok(())
    }
}

pub(crate) fn is_page_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".md")
}

pub(crate) fn check_path<'a>(
    path: &str,
    others: impl IntoIterator<Item = &'a str>,
) -> Result<(), Error> {
    let fine = path.len() <= MAX_PATH
        && path.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && !part.ends_with('.')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        });
    if !fine {
        return Err(refused(
            "A file's path is relative, of letters, digits, -, _ and ., without empty or hidden parts.",
        ));
    }
    let folded = path.to_ascii_lowercase();
    let mut taken: BTreeSet<String> = others.into_iter().map(str::to_ascii_lowercase).collect();
    taken.insert(SKILL_FILE.to_ascii_lowercase());
    let clash = taken.contains(&folded)
        || taken.iter().any(|other| {
            other.starts_with(&format!("{folded}/")) || folded.starts_with(&format!("{other}/"))
        });
    if clash {
        return Err(refused(
            "That path is taken in this skill, or names one of its files as a folder.",
        ));
    }
    Ok(())
}

fn mcp_seed(connects: McpConnects) -> &'static str {
    match connects {
        McpConnects::Command => "{\n  \"command\": \"\",\n  \"args\": [],\n  \"env\": {}\n}\n",
        McpConnects::Url => "{\n  \"url\": \"https://\",\n  \"headers\": {}\n}\n",
    }
}

fn codes_map(doc: &mut AutoCommit) -> Result<automerge::ObjId, Error> {
    match model::child(doc, &ROOT, CODES) {
        Some(map) => Ok(map),
        None => Ok(doc.put_object(ROOT, CODES, ObjType::Map)?),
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
        let pages = model::sorted(doc, PAGES)
            .into_iter()
            .map(|entry| Page {
                id: PageId::stored(&entry.id),
                parent: entry.get(PARENT).map(PageId::stored),
                title: entry.get(TITLE).unwrap_or_default().to_string(),
                kind: entry.get(CAPABILITY).map(str::to_string),
                description: entry.get(DESCRIPTION).unwrap_or_default().to_string(),
                front_matter: entry.get(FRONT_MATTER).unwrap_or_default().to_string(),
            })
            .collect();
        let placed: Vec<(BlockId, Option<PageId>)> = model::sorted(doc, CODES)
            .into_iter()
            .map(|entry| {
                (
                    BlockId::stored(&entry.id),
                    entry.get(PARENT).map(PageId::stored),
                )
            })
            .collect();
        let mut codes = Vec::new();
        for (id, parent) in placed {
            let content = self.doc(&Document::Code(id.clone()))?;
            let name = model::string(content, &ROOT, NAME).unwrap_or_default();
            codes.push(Code { id, parent, name });
        }
        Ok(Some(Content { area, pages, codes }))
    }

    pub(crate) fn content(&mut self) -> Result<Content, Error> {
        self.capability_content()?.ok_or(Error::NotFound)
    }

    pub fn capabilities(&mut self) -> Result<Option<CapabilityTree>, Error> {
        let Some(content) = self.capability_content()? else {
            return Ok(None);
        };
        let mut instructions = Vec::new();
        for page in content.instructions() {
            instructions.push(InstructionEntry {
                page: page.id.clone(),
                name: page.title.clone(),
                edited: self.edited(&CapabilityRef::Page(page.id.clone()))?,
            });
        }
        let mut skills = Vec::new();
        for page in content.skills() {
            let mut files = Vec::new();
            for (item, path) in content.files(&page.id) {
                files.push(SkillFile {
                    edited: self.edited(&item)?,
                    item,
                    path: path.to_string(),
                });
            }
            skills.push(SkillEntry {
                page: page.id.clone(),
                name: page.title.clone(),
                description: page.description.clone(),
                edited: self.edited(&CapabilityRef::Page(page.id.clone()))?,
                files,
            });
        }
        let mut mcp_servers = Vec::new();
        for code in content.mcp_servers() {
            mcp_servers.push(McpServerEntry {
                code: code.id.clone(),
                name: code.name.clone(),
                edited: self.edited(&CapabilityRef::Code(code.id.clone()))?,
            });
        }
        Ok(Some(CapabilityTree {
            area: content.area,
            instructions,
            skills,
            mcp_servers,
        }))
    }

    pub fn capability_item(&mut self, id: &str) -> Result<CapabilityRef, Error> {
        let content = self.content()?;
        if let Some(page) = PageId::parse(id).filter(|page| content.page(page).is_some()) {
            return Ok(CapabilityRef::Page(page));
        }
        BlockId::parse(id)
            .filter(|code| content.code(code).is_some())
            .map(CapabilityRef::Code)
            .ok_or(Error::NotFound)
    }

    fn edited(&mut self, item: &CapabilityRef) -> Result<Option<CapabilityEdit>, Error> {
        let document = match item {
            CapabilityRef::Page(page) => Document::Page(page.clone()),
            CapabilityRef::Code(code) => Document::Code(code.clone()),
        };
        Ok(self
            .store
            .history_of(&[document], None, 1)?
            .into_iter()
            .next()
            .map(|action| CapabilityEdit {
                actor: action.actor,
                at: action.at,
            }))
    }

    pub fn code_text(&mut self, code: &BlockId) -> Result<String, Error> {
        self.content()?.code(code).ok_or(Error::NotFound)?;
        self.stored_code_text(code)
    }

    pub(crate) fn stored_code_text(&mut self, code: &BlockId) -> Result<String, Error> {
        let doc = self.doc(&Document::Code(code.clone()))?;
        let text = model::child(doc, &ROOT, TEXT).ok_or(Error::NotFound)?;
        Ok(doc.text(&text)?)
    }

    pub(crate) fn capability_label(&mut self, item: &CapabilityRef) -> Option<(Kind, String)> {
        let area = self.capabilities_area().ok()??;
        let doc = self.doc(&Document::Area(area)).ok()?;
        match item {
            CapabilityRef::Page(page) => {
                let map = model::child(doc, &ROOT, PAGES)?;
                let entry = model::child(doc, &map, page.as_str())?;
                let kind = page_kind(model::string(doc, &entry, CAPABILITY).as_deref());
                Some((kind, model::string(doc, &entry, TITLE).unwrap_or_default()))
            }
            CapabilityRef::Code(code) => {
                let map = model::child(doc, &ROOT, CODES)?;
                let entry = model::child(doc, &map, code.as_str())?;
                let kind = match model::string(doc, &entry, PARENT) {
                    Some(_) => Kind::File,
                    None => Kind::McpServer,
                };
                let content = self.doc(&Document::Code(code.clone())).ok()?;
                Some((
                    kind,
                    model::string(content, &ROOT, NAME).unwrap_or_default(),
                ))
            }
        }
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
            | Mutation::AddSource { area, .. }
            | Mutation::AddRepositories { area, .. } => *area == fixed,
            Mutation::RenamePage { page, .. }
            | Mutation::DeletePage { page }
            | Mutation::MovePage { page, .. }
            | Mutation::DuplicatePage { page, .. }
            | Mutation::ProtectPage { page, .. } => self.area_of(page).ok() == Some(fixed),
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

    pub(crate) fn write_create_capabilities(
        &mut self,
        id: Option<&AreaId>,
    ) -> Result<Written, Error> {
        if self.capabilities_area()?.is_some() {
            return Err(refused("This Workspace already has its Capabilities."));
        }
        let mut written = self.write_create_area("Capabilities", id)?;
        let Some(Created::Area(area)) = &written.created else {
            return Err(Error::NotFound);
        };
        let workspace = self.doc(&Document::Workspace)?;
        let entry = model::live(workspace, AREAS, area.as_str()).ok_or(Error::NotFound)?;
        workspace.put(&entry, KIND, CAPABILITIES)?;
        written.changed.push(Changed::Capabilities);
        Ok(written)
    }

    pub(crate) fn write_new_instruction(
        &mut self,
        title: Option<&str>,
        id: Option<&PageId>,
    ) -> Result<Written, Error> {
        let content = self.content()?;
        if content.instructions().len() >= MAX_ENTRIES {
            return Err(Error::TooMany);
        }
        let title = match title {
            Some(title) => title.to_string(),
            None => (1..)
                .map(|n| match n {
                    1 => UNTITLED.to_string(),
                    n => format!("{UNTITLED} {n}"),
                })
                .find(|name| !content.taken(Kind::Instruction, name, None))
                .unwrap_or_default(),
        };
        check_instruction(&title)?;
        if content.taken(Kind::Instruction, &title, None) {
            return Err(refused("Another instruction has that name."));
        }
        self.capability_page(
            &content.area,
            None,
            &title,
            &[(CAPABILITY, INSTRUCTION)],
            id,
        )
    }

    pub(crate) fn write_new_skill(
        &mut self,
        name: &str,
        description: &str,
        id: Option<&PageId>,
        checked: bool,
    ) -> Result<Written, Error> {
        if checked {
            check_skill(name)?;
        } else {
            check_host_name(name)?;
        }
        check_description(description)?;
        let content = self.content()?;
        if content.taken(Kind::Skill, name, None) {
            return Err(refused("Another skill has that name."));
        }
        if content.skills().len() >= MAX_ENTRIES {
            return Err(Error::TooMany);
        }
        self.capability_page(
            &content.area,
            None,
            name,
            &[(CAPABILITY, SKILL), (DESCRIPTION, description)],
            id,
        )
    }

    fn capability_page(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        title: &str,
        fields: &[(&str, &str)],
        id: Option<&PageId>,
    ) -> Result<Written, Error> {
        let written = self.write_create_page(area, parent, title, id)?;
        let Some(Created::Page(page)) = &written.created else {
            return Err(Error::NotFound);
        };
        let doc = self.doc(&Document::Area(area.clone()))?;
        let entry = model::live(doc, PAGES, page.as_str()).ok_or(Error::NotFound)?;
        for (key, value) in fields {
            doc.put(&entry, *key, *value)?;
        }
        Ok(written)
    }

    pub(crate) fn write_add_skill_file(
        &mut self,
        skill: &PageId,
        path: &str,
        page: Option<&PageId>,
        code: Option<&BlockId>,
    ) -> Result<Written, Error> {
        let content = self.content()?;
        let owner = content.page(skill).ok_or(Error::NotFound)?;
        if owner.kind.as_deref() != Some(SKILL) {
            return Err(Error::WrongKind);
        }
        let files = content.files(skill);
        if files.len() + 1 >= MAX_ENTRIES {
            return Err(Error::TooMany);
        }
        check_path(path, files.iter().map(|(_, path)| *path))?;
        if is_page_path(path) {
            self.capability_page(&content.area, Some(skill), path, &[], page)
        } else {
            self.write_new_code(&content.area, Some(skill), path, "", code)
        }
    }

    pub(crate) fn write_new_mcp_server(
        &mut self,
        name: &str,
        text: &str,
        id: Option<&BlockId>,
    ) -> Result<Written, Error> {
        check_host_name(name)?;
        let content = self.content()?;
        let file = format!("{name}.json");
        if content.taken(Kind::McpServer, &file, None) {
            return Err(refused("Another MCP server has that name."));
        }
        if content.mcp_servers().len() >= MAX_ENTRIES {
            return Err(Error::TooMany);
        }
        self.write_new_code(&content.area, None, &file, text, id)
    }

    pub(crate) fn write_new_mcp_seed(
        &mut self,
        name: &str,
        connects: McpConnects,
        id: Option<&BlockId>,
    ) -> Result<Written, Error> {
        self.write_new_mcp_server(name, mcp_seed(connects), id)
    }

    fn write_new_code(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        name: &str,
        text: &str,
        id: Option<&BlockId>,
    ) -> Result<Written, Error> {
        check_text(text)?;
        let id = self.fresh_id(id, Document::Code, BlockId::new)?;
        let doc = self.doc(&Document::Area(area.clone()))?;
        let map = codes_map(doc)?;
        let siblings = model::sorted_in(doc, &map);
        let last = siblings.last().map(|entry| entry.id.as_str());
        let sort = model::sort_after(&siblings, last)?;
        let mut fields = vec![(SORT, sort.as_str())];
        if let Some(parent) = parent {
            fields.push((PARENT, parent.as_str()));
        }
        model::insert_in(doc, &map, id.as_str(), &fields)?;
        let mut content = model::document(&self.device);
        content.put(ROOT, NAME, name)?;
        let body = content.put_object(ROOT, TEXT, ObjType::Text)?;
        content.splice_text(&body, 0, 0, text)?;
        let mut written = Written::new(Document::Area(area.clone()), Changed::Pages(area.clone()));
        written.touched.push(Document::Code(id.clone()));
        written.created = Some(Created::Code(id.clone()));
        written.new.push((Document::Code(id), content));
        Ok(written)
    }

    pub(crate) fn write_rename_capability(
        &mut self,
        item: &CapabilityRef,
        name: &str,
    ) -> Result<Written, Error> {
        let content = self.content()?;
        let kind = content.kind(item).ok_or(Error::NotFound)?;
        match (kind, item) {
            (Kind::Instruction, CapabilityRef::Page(page)) => {
                check_instruction(name)?;
                if content.taken(kind, name, Some(item)) {
                    return Err(refused("Another instruction has that name."));
                }
                self.write_rename_page(page, name)
            }
            (Kind::Skill, CapabilityRef::Page(page)) => {
                check_skill(name)?;
                if content.taken(kind, name, Some(item)) {
                    return Err(refused("Another skill has that name."));
                }
                self.write_rename_page(page, name)
            }
            (Kind::McpServer, CapabilityRef::Code(code)) => {
                check_host_name(name)?;
                let file = format!("{name}.json");
                if content.taken(kind, &file, Some(item)) {
                    return Err(refused("Another MCP server has that name."));
                }
                self.write_code_name(&content.area, code, &file)
            }
            (Kind::File, _) => {
                let skill = match item {
                    CapabilityRef::Page(page) => content.page(page).and_then(|p| p.parent.clone()),
                    CapabilityRef::Code(code) => content.code(code).and_then(|c| c.parent.clone()),
                }
                .ok_or(Error::NotFound)?;
                if is_page_path(name) != matches!(item, CapabilityRef::Page(_)) {
                    return Err(Error::WrongKind);
                }
                let files = content.files(&skill);
                check_path(
                    name,
                    files
                        .iter()
                        .filter(|(other, _)| other != item)
                        .map(|(_, path)| *path),
                )?;
                match item {
                    CapabilityRef::Page(page) => self.write_rename_page(page, name),
                    CapabilityRef::Code(code) => self.write_code_name(&content.area, code, name),
                }
            }
            _ => Err(Error::WrongKind),
        }
    }

    fn write_code_name(
        &mut self,
        area: &AreaId,
        code: &BlockId,
        name: &str,
    ) -> Result<Written, Error> {
        let doc = self.doc(&Document::Code(code.clone()))?;
        doc.put(ROOT, NAME, name)?;
        Ok(Written::new(
            Document::Code(code.clone()),
            Changed::Pages(area.clone()),
        ))
    }

    pub(crate) fn write_delete_capability(
        &mut self,
        item: &CapabilityRef,
    ) -> Result<Written, Error> {
        let content = self.content()?;
        content.kind(item).ok_or(Error::NotFound)?;
        let doc = self.doc(&Document::Area(content.area.clone()))?;
        let map = codes_map(doc)?;
        let gone: Vec<&BlockId> = match item {
            CapabilityRef::Code(code) => vec![code],
            CapabilityRef::Page(page) => content
                .codes
                .iter()
                .filter(|code| code.parent.as_ref() == Some(page))
                .map(|code| &code.id)
                .collect(),
        };
        for code in gone {
            let entry = model::live_in(doc, &map, code.as_str()).ok_or(Error::NotFound)?;
            model::mark_deleted(doc, &entry)?;
        }
        let mut written = Written::new(
            Document::Area(content.area.clone()),
            Changed::Pages(content.area.clone()),
        );
        if let CapabilityRef::Page(page) = item {
            written.absorb(self.write_delete_page(page)?);
        }
        Ok(written)
    }

    pub(crate) fn check_code_text(&mut self, code: &BlockId, text: &str) -> Result<(), Error> {
        let content = self.content()?;
        let entry = content.code(code).ok_or(Error::NotFound)?;
        check_text(text)?;
        if entry.parent.is_none() {
            mcp_value::refuse_values(text)?;
        }
        Ok(())
    }

    pub(crate) fn write_code_text(&mut self, code: &BlockId, text: &str) -> Result<Written, Error> {
        self.check_code_text(code, text)?;
        let doc = self.doc(&Document::Code(code.clone()))?;
        let body = model::child(doc, &ROOT, TEXT).ok_or(Error::NotFound)?;
        doc.update_text(&body, text)?;
        Ok(Written::new(
            Document::Code(code.clone()),
            Changed::Capabilities,
        ))
    }

    pub(crate) fn write_skill_description(
        &mut self,
        skill: &PageId,
        description: &str,
    ) -> Result<Written, Error> {
        check_description(description)?;
        let content = self.content()?;
        if content.page(skill).and_then(|page| page.kind.as_deref()) != Some(SKILL) {
            return Err(Error::WrongKind);
        }
        self.write_page_field(skill, DESCRIPTION, description)
    }
}

pub(crate) fn fixed_areas(doc: &AutoCommit) -> Vec<AreaId> {
    model::sorted(doc, AREAS)
        .into_iter()
        .filter(|entry| entry.get(KIND) == Some(CAPABILITIES))
        .map(|entry| AreaId::stored(&entry.id))
        .collect()
}
