use std::collections::BTreeMap;

use capability_rules::{
    Paths, Room, SKILL_FILE, SkillNames, check_count, check_name, check_skill, check_text,
    check_together, skill_file,
};

use crate::capability::{CapabilityRef, Content, FRONT_MATTER, Held, Kind};
use crate::capability_checks::{check_instruction, refuse_own, refused, shared};
use crate::capability_set::{ExportedSet, default_set, exported_sets};
use crate::capability_taken::CapabilityVersions;
use crate::store::Store;
use crate::workspace::{Loaded, Workspace, Written};
use crate::{BlockId, Created, Document, Error, PageId, TakenSets, mcp_value};

pub(crate) type Items = BTreeMap<String, Option<String>>;
pub(crate) type Skills = BTreeMap<String, Option<BTreeMap<String, String>>>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapabilityExport {
    pub instructions: BTreeMap<String, String>,
    pub skills: BTreeMap<String, BTreeMap<String, String>>,
    pub mcp_servers: BTreeMap<String, String>,
    pub sets: Vec<ExportedSet>,
    pub default_set: Option<String>,
    pub instruction_ids: BTreeMap<String, String>,
    pub skill_ids: BTreeMap<String, String>,
    pub server_ids: BTreeMap<String, String>,
}

fn given<T>(items: &BTreeMap<String, Option<T>>) -> impl Iterator<Item = (&str, &T)> + Clone {
    items
        .iter()
        .filter_map(|(name, item)| Some((name.as_str(), item.as_ref()?)))
}

fn skill_files(files: &BTreeMap<String, String>) -> impl Iterator<Item = (&str, &str)> {
    let files = files.iter().filter(|(path, _)| *path != SKILL_FILE);
    files.map(|(path, text)| (path.as_str(), text.as_str()))
}

fn check_take_over(instructions: &Items, skills: &Skills, mcp: &Items) -> Result<(), Error> {
    let mut room = Room::for_content();
    for (name, text) in instructions {
        check_instruction(name)?;
        shared(text.as_deref().map_or(Ok(()), |text| {
            check_text(&format!("The instruction {name}"), text)?;
            room.take(&(name, text))
        }))?;
    }
    for name in skills.keys() {
        shared(check_name(name))?;
    }
    shared(given(skills).try_for_each(|(name, files)| check_skill(name, files)))?;
    shared(check_together(given(skills), &mut room))?;
    for (name, text) in mcp {
        shared(check_name(name))?;
        if let Some(text) = text {
            shared(check_text(&format!("The MCP server {name}"), text))?;
            shared(room.take_server(name, &mcp_value::without_values(text)?))?;
        }
    }
    Ok(())
}

fn twice(kind: Kind, name: &str) -> Error {
    let word = kind.word();
    refused(&format!(
        "Two {word}s have the name {name}; rename or delete one."
    ))
}

fn hold(items: &mut BTreeMap<String, String>, held: &Held, text: String) -> Result<(), Error> {
    let name = held.kind.shown_name(&held.name);
    match items.insert(name.to_owned(), text) {
        None => Ok(()),
        Some(_) => Err(twice(held.kind, name)),
    }
}

fn only<'a>(content: &'a Content, kind: Kind, name: &str) -> Result<Option<&'a Held>, Error> {
    let named = |held: &&Held| held.kind == kind && kind.shown_name(&held.name) == name;
    let mut held = content.items.iter().filter(named);
    match (held.next(), held.next()) {
        (_, Some(_)) => Err(twice(kind, name)),
        (one, None) => Ok(one),
    }
}

impl<S: Store> Workspace<S> {
    fn exported(&mut self, held: &Held) -> Result<String, Error> {
        let text = match &held.id {
            CapabilityRef::Page(page) => self.capability_text(page)?.text,
            CapabilityRef::Code(code) => self.stored_code_text(code)?,
        };
        let text = match held.kind {
            Kind::Skill => {
                skill_file::render(&held.name, &held.description, &held.front_matter, &text)
            }
            _ => text,
        };
        let what = format!("The {} {}", held.kind.word(), held.name);
        shared(check_text(&what, &text))?;
        Ok(text)
    }

    fn exported_instruction(&mut self, held: &Held, room: &mut Room) -> Result<String, Error> {
        let text = self.exported(held)?;
        shared(room.take(&(&held.name, &text)))?;
        Ok(text)
    }

    fn exported_server(&mut self, held: &Held, room: &mut Room) -> Result<String, Error> {
        let text = self.exported(held)?;
        shared(room.take_server(held.kind.shown_name(&held.name), &text))?;
        Ok(text)
    }

    fn exported_skill(
        &mut self,
        content: &Content,
        held: &Held,
        room: &mut Room,
    ) -> Result<BTreeMap<String, String>, Error> {
        let within = |refused| format!("In the skill {}: {refused}", held.name);
        let own = content.files(held.id.page()?);
        shared(check_count("files in a skill", own.len() + 1).map_err(within))?;
        shared(room.take(&held.name))?;
        let mut files = BTreeMap::new();
        let mut paths = Paths::default();
        let own = own.into_iter().map(|file| (file.name.as_str(), file));
        for (path, file) in std::iter::once((SKILL_FILE, held)).chain(own) {
            shared(paths.add(path).map_err(within))?;
            let text = self.exported(file)?;
            shared(room.take(&(path, &text)))?;
            files.insert(path.to_owned(), text);
        }
        Ok(files)
    }

    pub(crate) fn versions_like(
        &mut self,
        wanted: &CapabilityVersions,
    ) -> Result<CapabilityVersions, Error> {
        let content = self.content()?;
        let mut room = Room::for_content();
        let mut found = CapabilityVersions::default();
        for name in wanted.instructions.keys() {
            let held = only(&content, Kind::Instruction, name)?;
            let text = held.map(|held| self.exported_instruction(held, &mut room));
            found.instructions.insert(name.clone(), text.transpose()?);
        }
        for name in wanted.skills.keys() {
            let held = only(&content, Kind::Skill, name)?;
            let files = held.map(|held| self.exported_skill(&content, held, &mut room));
            found.skills.insert(name.clone(), files.transpose()?);
        }
        for name in wanted.mcp_servers.keys() {
            let held = only(&content, Kind::McpServer, name)?;
            let text = held.map(|held| self.exported_server(held, &mut room));
            found.mcp_servers.insert(name.clone(), text.transpose()?);
        }
        Ok(found)
    }

    pub fn export_capabilities(&mut self) -> Result<CapabilityExport, Error> {
        self.export_within(Room::for_content())
    }

    pub(crate) fn export_within(&mut self, mut room: Room) -> Result<CapabilityExport, Error> {
        let mut export = CapabilityExport::default();
        let Some(content) = self.capability_content()? else {
            return Ok(export);
        };
        let id = |held: &Held| held.id.as_str().to_owned();
        let of_kind = |kind| {
            let held = content.of_kind(kind);
            shared(check_count(&format!("{}s", kind.word()), held.len()))?;
            Ok::<_, Error>(held)
        };
        for held in of_kind(Kind::Instruction)? {
            let text = self.exported_instruction(held, &mut room)?;
            hold(&mut export.instructions, held, text)?;
            export.instruction_ids.insert(held.name.clone(), id(held));
        }
        let mut names = SkillNames::default();
        for held in of_kind(Kind::Skill)? {
            refuse_own(&held.name)?;
            shared(names.add(&held.name, None))?;
            let files = self.exported_skill(&content, held, &mut room)?;
            export.skills.insert(held.name.clone(), files);
            export.skill_ids.insert(held.name.clone(), id(held));
        }
        for held in of_kind(Kind::McpServer)? {
            let text = self.exported_server(held, &mut room)?;
            hold(&mut export.mcp_servers, held, text)?;
            let name = held.kind.shown_name(&held.name).to_owned();
            export.server_ids.insert(name, id(held));
        }
        let doc = self.doc(&Document::Area(content.area.clone()))?;
        export.sets = exported_sets(doc, &content);
        shared(export.sets.iter().try_for_each(|set| room.take(set)))?;
        export.default_set = default_set(doc).map(|set| set.to_string());
        Ok(export)
    }

    pub(crate) fn write_take_over(
        &mut self,
        host: &str,
        (instructions, skills, mcp): (&Items, &Skills, &Items),
        sets: &TakenSets,
    ) -> Result<Written, Error> {
        let entries = instructions.len() + skills.len() + mcp.len();
        if entries + sets.sets.len() == 0 {
            return Err(Error::NoChange);
        }
        check_take_over(instructions, skills, mcp)?;
        let fits = self.export_capabilities().is_ok();
        self.check_taken_sets(sets)?;
        let first = self.never_had_a_set()?;
        let (_, mut written) = self.catalog_doc()?;
        self.write_removed(Kind::Instruction, instructions, &mut written)?;
        for (name, text) in given(instructions) {
            let item = match self.content()?.named(Kind::Instruction, name) {
                Some(item) => item.clone(),
                None => {
                    let made = self.write_new_instruction(Some(name), None)?;
                    self.keep_new(made, &mut written)?
                }
            };
            written.absorb(self.write_text(&item, text)?);
        }
        self.write_removed(Kind::Skill, skills, &mut written)?;
        for (name, files) in given(skills) {
            let md = skill_file::parse(&files[SKILL_FILE]);
            let item = match self.content()?.named(Kind::Skill, name) {
                Some(item) => {
                    written.absorb(self.write_skill_description(item.page()?, &md.description)?);
                    item.clone()
                }
                None => {
                    let id: Option<PageId> =
                        self.unused(sets.skill_ids.get(name), Document::Page)?;
                    let made = self.add_skill(name, &md.description, id.as_ref())?;
                    self.keep_new(made, &mut written)?
                }
            };
            let skill = item.page()?;
            written.absorb(self.write_page_field(skill, FRONT_MATTER, &md.front_matter)?);
            written.absorb(self.write_text(&item, &md.body)?);
            let content = self.content()?;
            let held = content.files(skill);
            for file in held.iter().filter(|file| !files.contains_key(&file.name)) {
                written.absorb(self.write_delete_capability(&file.id)?);
            }
            for (path, text) in skill_files(files) {
                let file = match held.iter().find(|file| file.name == path) {
                    Some(file) => file.id.clone(),
                    None => {
                        let made = self.write_add_skill_file(skill, path, None, None)?;
                        self.keep_new(made, &mut written)?
                    }
                };
                written.absorb(self.write_text(&file, text)?);
            }
        }
        self.write_removed(Kind::McpServer, mcp, &mut written)?;
        for (name, text) in given(mcp) {
            let text = mcp_value::without_values(text)?;
            match self.content()?.named(Kind::McpServer, name) {
                Some(item) => {
                    written.absorb(self.write_text(item, &text)?);
                }
                None => {
                    let id: Option<BlockId> =
                        self.unused(sets.server_ids.get(name), Document::Code)?;
                    let made = self.write_new_mcp_server(name, &text, id.as_ref())?;
                    self.keep_new(made, &mut written)?;
                }
            }
        }
        if !self.write_taken_sets(host, sets)? && first {
            self.write_everyday()?;
        }
        if fits {
            self.export_capabilities()?;
        }
        written.touched.sort_by_key(Document::key);
        written.touched.dedup();
        Ok(written)
    }

    fn write_removed<T>(
        &mut self,
        kind: Kind,
        items: &BTreeMap<String, Option<T>>,
        written: &mut Written,
    ) -> Result<(), Error> {
        for (name, _) in items.iter().filter(|(_, item)| item.is_none()) {
            if let Some(item) = self.content()?.named(kind, name) {
                written.absorb(self.write_delete_capability(item)?);
            }
        }
        Ok(())
    }

    fn keep_new(
        &mut self,
        mut made: Written,
        written: &mut Written,
    ) -> Result<CapabilityRef, Error> {
        for (document, doc) in made.new.drain(..) {
            self.docs.insert(document, Loaded::new(doc, 0));
        }
        let item = match made.created.take() {
            Some(Created::Page(page)) => CapabilityRef::Page(page),
            Some(Created::Code(code)) => CapabilityRef::Code(code),
            _ => return Err(Error::NotFound),
        };
        written.absorb(made);
        Ok(item)
    }

    fn write_text(&mut self, item: &CapabilityRef, text: &str) -> Result<Written, Error> {
        match item {
            CapabilityRef::Page(page) => self.write_markdown_body(page, text),
            CapabilityRef::Code(code) => self.write_code_text(code, text),
        }
    }
}
