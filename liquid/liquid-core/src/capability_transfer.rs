use std::collections::BTreeMap;

use crate::capability::{CapabilityRef, FRONT_MATTER, Kind};
use crate::capability_rules::{
    SKILL_FILE, check_description, check_host_name, check_instruction, check_path, check_text,
    refused,
};
use crate::capability_sent::CapabilityName;
use crate::capability_set::{ExportedSet, default_set, exported_sets};
use crate::skill_file;
use crate::store::Store;
use crate::workspace::{Loaded, Workspace, Written};
use crate::{BlockId, Created, Document, Error, PageId, TakenSets, mcp_value};

const MAX_TOTAL: usize = 8 * 1024 * 1024;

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
    pub taken: BTreeMap<String, CapabilityName>,
}

struct Room(usize);

impl Room {
    fn take(&mut self, text: String) -> Result<String, Error> {
        check_text(&text)?;
        self.0 = self.0.checked_sub(text.len()).ok_or(Error::TooLarge)?;
        Ok(text)
    }
}

fn given<T>(items: &BTreeMap<String, Option<T>>) -> impl Iterator<Item = (&str, &T)> {
    items
        .iter()
        .filter_map(|(name, item)| Some((name.as_str(), item.as_ref()?)))
}

fn skill_files(files: &BTreeMap<String, String>) -> impl Iterator<Item = (&str, &str)> {
    let files = files.iter().filter(|(path, _)| *path != SKILL_FILE);
    files.map(|(path, text)| (path.as_str(), text.as_str()))
}

fn check_take_over(instructions: &Items, skills: &Skills, mcp: &Items) -> Result<(), Error> {
    for (name, text) in instructions {
        check_instruction(name)?;
        text.as_deref().map_or(Ok(()), check_text)?;
    }
    for (name, files) in skills {
        check_host_name(name)?;
        let Some(files) = files else { continue };
        let Some(skill) = files.get(SKILL_FILE) else {
            return Err(refused("A skill needs a SKILL.md."));
        };
        check_text(skill)?;
        check_description("skill", &skill_file::parse(skill).description)?;
        let mut seen: Vec<&str> = Vec::new();
        for (path, text) in skill_files(files) {
            check_path(path, seen.iter().copied())?;
            check_text(text)?;
            seen.push(path);
        }
    }
    for (name, text) in mcp {
        check_host_name(name)?;
        if let Some(text) = text {
            check_text(text)?;
            mcp_value::without_values(text)?;
        }
    }
    Ok(())
}

impl<S: Store> Workspace<S> {
    fn exported(&mut self, item: &CapabilityRef) -> Result<String, Error> {
        match item {
            CapabilityRef::Page(page) => Ok(self.capability_text(page)?.text),
            CapabilityRef::Code(code) => self.stored_code_text(code),
        }
    }

    pub fn export_capabilities(&mut self) -> Result<CapabilityExport, Error> {
        self.export_within(MAX_TOTAL)
    }

    pub(crate) fn export_within(&mut self, limit: usize) -> Result<CapabilityExport, Error> {
        let mut export = CapabilityExport::default();
        let mut room = Room(limit);
        let Some(content) = self.capability_content()? else {
            return Ok(export);
        };
        for held in content.of_kind(Kind::Instruction) {
            let text = room.take(self.exported(&held.id)?)?;
            export.instructions.insert(held.name.clone(), text);
            let id = held.id.as_str().to_owned();
            export.instruction_ids.insert(held.name.clone(), id);
        }
        for held in content.of_kind(Kind::Skill) {
            let body = self.exported(&held.id)?;
            let skill =
                skill_file::render(&held.name, &held.description, &held.front_matter, &body);
            let mut files = BTreeMap::from([(SKILL_FILE.to_string(), room.take(skill)?)]);
            for file in content.files(held.id.page()?) {
                files.insert(file.name.clone(), room.take(self.exported(&file.id)?)?);
            }
            export.skills.insert(held.name.clone(), files);
            let id = held.id.as_str().to_owned();
            export.skill_ids.insert(held.name.clone(), id);
        }
        for held in content.of_kind(Kind::McpServer) {
            let name = held.kind.shown_name(&held.name).to_owned();
            let id = held.id.as_str().to_owned();
            export.server_ids.insert(name.clone(), id);
            let text = room.take(self.exported(&held.id)?)?;
            export.mcp_servers.insert(name, text);
        }
        export.taken = self.take_overs(&content)?;
        let doc = self.doc(&Document::Area(content.area.clone()))?;
        export.sets = exported_sets(doc, &content);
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
        self.check_taken_sets(sets)?;
        let first = self.never_had_a_set()?;
        let (_, mut written) = self.catalog_doc()?;
        self.write_removed(Kind::Instruction, instructions, &mut written)?;
        for (name, text) in given(instructions) {
            let item = match self.content()?.named(Kind::Instruction, name) {
                Some(item) => {
                    written.replace(item);
                    item.clone()
                }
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
                    written.replace(item);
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
                    written.replace(item);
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
                written.replace(item);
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
