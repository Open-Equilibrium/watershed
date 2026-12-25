use automerge::transaction::Transactable;
use automerge::{ObjType, ROOT};
use capability_rules::{
    MAX_ENTRIES, Paths, SKILL_FILE, SkillNames, check_count, check_name, check_server_name,
    check_text, skill_file,
};

use crate::capability::{
    CAPABILITIES, CAPABILITY, CODES, CapabilityRef, Content, DESCRIPTION, FRONT_MATTER, Held,
    INSTRUCTION, Kind, McpConnects, SKILL,
};
use crate::capability_checks::{
    check_description, check_instruction, check_skill, is_page_path, refuse_own, refused, shared,
};
use crate::capability_set::leave_sets;
use crate::model::{self, AREAS, KIND, NAME, PAGES, PARENT, TEXT};
use crate::root_map;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::{AreaId, BlockId, Changed, Created, Document, Error, PageId, Place, mcp_value};

const UNTITLED: &str = "Untitled";

fn mcp_seed(connects: McpConnects) -> &'static str {
    match connects {
        McpConnects::Command => "{\n  \"command\": \"\",\n  \"args\": [],\n  \"env\": {}\n}\n",
        McpConnects::Url => "{\n  \"url\": \"https://\",\n  \"headers\": {}\n}\n",
    }
}

fn refuse_taken(
    content: &Content,
    kind: Kind,
    name: &str,
    except: Option<&CapabilityRef>,
) -> Result<(), Error> {
    let others = (content.items.iter()).filter(|held| Some(&held.id) != except);
    let stored = kind.stored_name(name);
    if kind != Kind::File
        && others
            .clone()
            .any(|held| held.kind == kind && held.name == stored)
    {
        let word = kind.word();
        return Err(refused(&format!("Another {word} has that name.")));
    }
    if kind == Kind::Skill {
        refuse_own(name)?;
        let mut names = SkillNames::default();
        for held in others.filter(|held| held.kind == kind) {
            let _ = names.add(&held.name, None);
        }
        shared(names.add(name, None))?;
    }
    Ok(())
}

fn check_path(path: &str, files: &[&Held], except: Option<&CapabilityRef>) -> Result<(), Error> {
    let others = files.iter().filter(|file| Some(&file.id) != except);
    let others = others.map(|file| file.name.as_str());
    shared(Paths::of(others.chain([SKILL_FILE])).add(path))
}

fn untitled(content: &Content) -> Result<String, Error> {
    let mut names = (1..=MAX_ENTRIES).map(|n| match n {
        1 => UNTITLED.to_owned(),
        n => format!("{UNTITLED} {n}"),
    });
    names
        .find(|name| content.named(Kind::Instruction, name).is_none())
        .ok_or(Error::TooMany)
}

fn check_new(content: &Content, kind: Kind, name: &str) -> Result<(), Error> {
    refuse_taken(content, kind, name, None)?;
    let words = format!("{}s", kind.word());
    shared(check_count(&words, content.of_kind(kind).len() + 1))
}

impl<S: Store> Workspace<S> {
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
        let title = title.map_or_else(|| untitled(&content), |title| Ok(title.to_owned()))?;
        check_instruction(&title)?;
        check_new(&content, Kind::Instruction, &title)?;
        let fields = [(CAPABILITY, INSTRUCTION)];
        self.capability_page(&content.area, None, &title, &fields, id)
    }

    pub(crate) fn write_new_skill(
        &mut self,
        name: &str,
        description: &str,
        by_name: bool,
        id: Option<&PageId>,
    ) -> Result<Written, Error> {
        check_skill(name)?;
        let mut written = self.add_skill(name, description, id)?;
        if by_name && let Some(Created::Page(page)) = written.created.clone() {
            written.absorb(self.write_skill_by_name(&page, true)?);
        }
        Ok(written)
    }

    pub(crate) fn add_skill(
        &mut self,
        name: &str,
        description: &str,
        id: Option<&PageId>,
    ) -> Result<Written, Error> {
        check_description("skill", description)?;
        let content = self.content()?;
        check_new(&content, Kind::Skill, name)?;
        let fields = [(CAPABILITY, SKILL), (DESCRIPTION, description)];
        self.capability_page(&content.area, None, name, &fields, id)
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
        if content.find(&CapabilityRef::Page(skill.clone()))?.kind != Kind::Skill {
            return Err(Error::WrongKind);
        }
        let files = content.files(skill);
        shared(check_count("files in a skill", files.len() + 2))?;
        check_path(path, &files, None)?;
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
        shared(check_name(name))?;
        let content = self.content()?;
        check_new(&content, Kind::McpServer, name)?;
        let file = Kind::McpServer.stored_name(name);
        self.write_new_code(&content.area, None, &file, text, id)
    }

    pub(crate) fn write_new_mcp_seed(
        &mut self,
        name: &str,
        connects: McpConnects,
        id: Option<&BlockId>,
    ) -> Result<Written, Error> {
        shared(check_server_name(name))?;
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
        shared(check_text(&format!("The file {name}"), text))?;
        let id = self.fresh_id(id, Document::Code, BlockId::new)?;
        let doc = self.doc(&Document::Area(area.clone()))?;
        let map = model::top(doc, CODES)?;
        let held = model::Siblings::read(doc, &map, |_| true);
        let entry = model::insert_at(doc, &map, &held, Place::Last, id.as_str(), &[])?;
        if let Some(parent) = parent {
            doc.put(&entry, PARENT, parent.as_str())?;
        }
        let mut content = root_map::document(root_map::CODE, &self.device);
        content.put(ROOT, NAME, name)?;
        let body = content.put_object(ROOT, TEXT, ObjType::Text)?;
        content.splice_text(&body, 0, 0, text)?;
        let mut written = Written::pages(area);
        written.created = Some(Created::Code(id.clone()));
        written.hold(Document::Code(id), content);
        Ok(written)
    }

    pub(crate) fn write_rename_capability(
        &mut self,
        item: &CapabilityRef,
        name: &str,
    ) -> Result<Written, Error> {
        let content = self.content()?;
        let held = content.find(item)?;
        match held.kind {
            Kind::Instruction => check_instruction(name)?,
            Kind::Skill => check_skill(name)?,
            Kind::McpServer => shared(check_server_name(name))?,
            Kind::File => {
                let skill = held.parent.as_ref().ok_or(Error::NotFound)?;
                if is_page_path(name) != item.page().is_ok() {
                    return Err(Error::WrongKind);
                }
                check_path(name, &content.files(skill), Some(item))?;
            }
        }
        refuse_taken(&content, held.kind, name, Some(item))?;
        let stored = held.kind.stored_name(name);
        match item {
            CapabilityRef::Page(page) => self.write_rename_page(page, &stored),
            CapabilityRef::Code(code) => {
                let document = Document::Code(code.clone());
                self.doc(&document)?.put(ROOT, NAME, stored)?;
                Ok(Written::new(document, Changed::Pages(content.area)))
            }
        }
    }

    pub(crate) fn write_delete_capability(
        &mut self,
        item: &CapabilityRef,
    ) -> Result<Written, Error> {
        let content = self.content()?;
        content.find(item)?;
        let doc = self.doc(&Document::Area(content.area.clone()))?;
        for held in &content.items {
            let inside = item.page().is_ok() && held.parent.as_ref() == item.page().ok();
            if let CapabilityRef::Code(code) = &held.id
                && (held.id == *item || inside)
            {
                let entry = model::live(doc, CODES, code.as_str()).ok_or(Error::NotFound)?;
                model::mark_deleted(doc, &entry)?;
            }
        }
        leave_sets(doc, item.as_str())?;
        let mut written = Written::pages(&content.area);
        if let CapabilityRef::Page(page) = item {
            written.absorb(self.write_delete_page(page)?);
        }
        Ok(written)
    }

    pub(crate) fn check_code_text(&mut self, code: &BlockId, text: &str) -> Result<(), Error> {
        let content = self.content()?;
        let held = content.find(&CapabilityRef::Code(code.clone()))?;
        shared(check_text(&format!("The file {}", held.name), text))?;
        if held.kind == Kind::McpServer {
            mcp_value::refuse_values(text)?;
        }
        Ok(())
    }

    pub(crate) fn write_code_text(&mut self, code: &BlockId, text: &str) -> Result<Written, Error> {
        self.check_code_text(code, text)?;
        let document = Document::Code(code.clone());
        let doc = self.doc(&document)?;
        let body = model::child(doc, &ROOT, TEXT).ok_or(Error::NotFound)?;
        doc.update_text(&body, text)?;
        Ok(Written::new(document, Changed::Capabilities))
    }

    pub(crate) fn write_skill_description(
        &mut self,
        skill: &PageId,
        description: &str,
    ) -> Result<Written, Error> {
        check_description("skill", description)?;
        self.front_matter_of(skill)?;
        self.write_page_field(skill, DESCRIPTION, description)
    }

    pub(crate) fn write_skill_by_name(
        &mut self,
        skill: &PageId,
        by_name: bool,
    ) -> Result<Written, Error> {
        let front_matter = skill_file::with_by_name(&self.front_matter_of(skill)?, by_name);
        self.write_page_field(skill, FRONT_MATTER, &front_matter)
    }

    fn front_matter_of(&mut self, skill: &PageId) -> Result<String, Error> {
        let mut content = self.content()?.items.into_iter();
        let skill = CapabilityRef::Page(skill.clone());
        content
            .find(|held| held.id == skill && held.kind == Kind::Skill)
            .map(|held| held.front_matter)
            .ok_or(Error::WrongKind)
    }
}
