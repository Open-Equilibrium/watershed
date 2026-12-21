use std::collections::BTreeMap;

use crate::capability::{
    self, CapabilityRef, FRONT_MATTER, SKILL_FILE, check_description, check_host_name,
    check_instruction, check_path, check_text, is_page_path,
};
use crate::skill_file;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::{Changed, Created, Document, Error, Mutation, PageId, mcp_value};

const MAX_TOTAL: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapabilitySet {
    pub instructions: BTreeMap<String, String>,
    pub skills: BTreeMap<String, BTreeMap<String, String>>,
    pub mcp_servers: BTreeMap<String, String>,
}

pub(crate) type Items = BTreeMap<String, Option<String>>;
pub(crate) type Skills = BTreeMap<String, Option<BTreeMap<String, String>>>;

fn plural(count: usize, one: &str, many: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        count => format!("{count} {many}"),
    }
}

pub(crate) fn take_over_title(
    host: &str,
    instructions: &Items,
    skills: &Skills,
    mcp: &Items,
) -> String {
    let single = instructions
        .keys()
        .chain(skills.keys())
        .cloned()
        .chain(mcp.keys().map(|name| format!("{name}.json")))
        .collect::<Vec<_>>();
    if let [only] = single.as_slice() {
        return format!("Took over {only} from {host}");
    }
    let parts: Vec<String> = [
        (instructions.len(), "instruction", "instructions"),
        (skills.len(), "skill", "skills"),
        (mcp.len(), "MCP server", "MCP servers"),
    ]
    .into_iter()
    .filter(|(count, ..)| *count > 0)
    .map(|(count, one, many)| plural(count, one, many))
    .collect();
    let listed = match parts.as_slice() {
        [] => "nothing".to_string(),
        [one] => one.clone(),
        [head @ .., tail] => format!("{} and {tail}", head.join(", ")),
    };
    format!("Took over {listed} from {host}")
}

fn removals_first<T>(
    items: &BTreeMap<String, Option<T>>,
) -> impl Iterator<Item = (&String, &Option<T>)> {
    let removed = items.iter().filter(|(_, item)| item.is_none());
    removed.chain(items.iter().filter(|(_, item)| item.is_some()))
}

fn check_take_over(instructions: &Items, skills: &Skills, mcp: &Items) -> Result<(), Error> {
    if instructions.is_empty() && skills.is_empty() && mcp.is_empty() {
        return Err(Error::NoChange);
    }
    for (name, text) in instructions {
        check_instruction(name)?;
        text.as_deref().map_or(Ok(()), check_text)?;
    }
    for (name, files) in skills {
        check_host_name(name)?;
        let Some(files) = files else { continue };
        let Some(skill) = files.get(SKILL_FILE) else {
            return Err(Error::Refused("A skill needs a SKILL.md.".into()));
        };
        check_text(skill)?;
        check_description(&skill_file::parse(skill).description)?;
        let mut seen: Vec<&str> = Vec::new();
        for (path, text) in files.iter().filter(|(path, _)| *path != SKILL_FILE) {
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
    pub fn export_capabilities(&mut self) -> Result<CapabilitySet, Error> {
        let mut set = CapabilitySet::default();
        let Some(content) = self.capability_content()? else {
            return Ok(set);
        };
        for page in content.instructions() {
            let text = self.capability_text(&page.id)?.text;
            set.instructions.insert(page.title.clone(), text);
        }
        for page in content.skills() {
            let mut files = BTreeMap::new();
            let body = self.capability_text(&page.id)?.text;
            files.insert(
                SKILL_FILE.to_string(),
                skill_file::render(&page.title, &page.description, &page.front_matter, &body),
            );
            for (item, path) in content.files(&page.id) {
                let text = match &item {
                    CapabilityRef::Page(id) => self.capability_text(id)?.text,
                    CapabilityRef::Code(id) => self.stored_code_text(id)?,
                };
                files.insert(path.to_string(), text);
            }
            set.skills.insert(page.title.clone(), files);
        }
        for code in content.mcp_servers() {
            let name = code.name.strip_suffix(".json").unwrap_or(&code.name);
            set.mcp_servers
                .insert(name.to_string(), self.stored_code_text(&code.id)?);
        }
        let texts = set
            .instructions
            .values()
            .chain(set.skills.values().flat_map(BTreeMap::values))
            .chain(set.mcp_servers.values());
        let mut total = 0;
        for text in texts {
            check_text(text)?;
            total += text.len();
        }
        if total > MAX_TOTAL {
            return Err(Error::TooLarge);
        }
        Ok(set)
    }

    pub(crate) fn write_take_over(
        &mut self,
        instructions: &Items,
        skills: &Skills,
        mcp: &Items,
    ) -> Result<Written, Error> {
        check_take_over(instructions, skills, mcp)?;
        let area = self.capabilities_area()?.ok_or(Error::NotFound)?;
        let mut written = Written::new(Document::Area(area.clone()), Changed::Capabilities);
        for (name, text) in removals_first(instructions) {
            let content = self.content()?;
            let found = content.instruction_named(name).map(|page| page.id.clone());
            match (found, text) {
                (Some(page), Some(text)) => {
                    written.absorb(self.write_markdown_body(&page, text)?);
                }
                (None, Some(text)) => {
                    let made = self.write_new_instruction(Some(name), None)?;
                    let page = self.created_page(made, &mut written)?;
                    written.absorb(self.write_markdown_body(&page, text)?);
                }
                (Some(page), None) => {
                    written.absorb(self.write_delete_capability(&CapabilityRef::Page(page))?);
                }
                (None, None) => {}
            }
        }
        for (name, files) in removals_first(skills) {
            let content = self.content()?;
            let found = content.skill_named(name).map(|page| page.id.clone());
            match (found, files) {
                (found, Some(files)) => {
                    let md = skill_file::parse(&files[SKILL_FILE]);
                    let skill = match found {
                        Some(skill) => {
                            written.absorb(self.write_skill_description(&skill, &md.description)?);
                            skill
                        }
                        None => {
                            let made = self.write_new_skill(name, &md.description, None, false)?;
                            self.created_page(made, &mut written)?
                        }
                    };
                    written.absorb(self.write_page_field(
                        &skill,
                        FRONT_MATTER,
                        &md.front_matter,
                    )?);
                    written.absorb(self.write_markdown_body(&skill, &md.body)?);
                    self.replace_files(&skill, files, &mut written)?;
                }
                (Some(skill), None) => {
                    written.absorb(self.write_delete_capability(&CapabilityRef::Page(skill))?);
                }
                (None, None) => {}
            }
        }
        for (name, text) in removals_first(mcp) {
            let content = self.content()?;
            let found = content.mcp_named(name).map(|code| code.id.clone());
            match (found, text) {
                (Some(code), Some(text)) => {
                    let text = mcp_value::without_values(text)?;
                    written.absorb(self.write_code_text(&code, &text)?);
                }
                (None, Some(text)) => {
                    let text = mcp_value::without_values(text)?;
                    let made = self.write_new_mcp_server(name, &text, None)?;
                    self.keep_new(made, &mut written);
                }
                (Some(code), None) => {
                    written.absorb(self.write_delete_capability(&CapabilityRef::Code(code))?);
                }
                (None, None) => {}
            }
        }
        written.touched.sort_by_key(Document::key);
        written.touched.dedup();
        Ok(written)
    }

    fn keep_new(&mut self, mut made: Written, written: &mut Written) -> Option<Created> {
        for (document, doc) in made.new.drain(..) {
            self.docs
                .insert(document, crate::workspace::Loaded::new(doc, 0));
        }
        let created = made.created.take();
        written.absorb(made);
        created
    }

    fn created_page(&mut self, made: Written, written: &mut Written) -> Result<PageId, Error> {
        match self.keep_new(made, written) {
            Some(Created::Page(page)) => Ok(page),
            _ => Err(Error::NotFound),
        }
    }

    fn replace_files(
        &mut self,
        skill: &PageId,
        files: &BTreeMap<String, String>,
        written: &mut Written,
    ) -> Result<(), Error> {
        let content = self.content()?;
        let held: Vec<(CapabilityRef, String)> = content
            .files(skill)
            .into_iter()
            .map(|(item, path)| (item, path.to_string()))
            .collect();
        for (item, path) in &held {
            if !files.contains_key(path) {
                written.absorb(self.write_delete_capability(item)?);
            }
        }
        for (path, text) in files.iter().filter(|(path, _)| *path != SKILL_FILE) {
            let item = match held.iter().find(|(_, held)| held == path) {
                Some((item, _)) => item.clone(),
                None => {
                    let made = self.write_add_skill_file(skill, path, None, None)?;
                    match self.keep_new(made, written) {
                        Some(Created::Page(page)) => CapabilityRef::Page(page),
                        Some(Created::Code(code)) => CapabilityRef::Code(code),
                        _ => return Err(Error::NotFound),
                    }
                }
            };
            match item {
                CapabilityRef::Page(page) if is_page_path(path) => {
                    written.absorb(self.write_markdown_body(&page, text)?);
                }
                CapabilityRef::Code(code) => written.absorb(self.write_code_text(&code, text)?),
                CapabilityRef::Page(_) => return Err(Error::WrongKind),
            }
        }
        Ok(())
    }
}

pub(crate) fn title(
    workspace_label: Option<(capability::Kind, String)>,
    mutation: &Mutation,
) -> String {
    let quoted = |name: &str| format!("“{name}”");
    let labelled = |verb: &str| {
        workspace_label.as_ref().map_or_else(
            || format!("{verb} a capability"),
            |(kind, name)| format!("{verb} the {} {}", kind.word(), quoted(name)),
        )
    };
    match mutation {
        Mutation::CreateCapabilities { .. } => "Created Capabilities".into(),
        Mutation::NewInstruction { .. } => "Created an instruction".into(),
        Mutation::NewSkill { name, .. } => format!("Created the skill {}", quoted(name)),
        Mutation::AddSkillFile { path, .. } => format!("Added {}", quoted(path)),
        Mutation::NewMcpServer { name, .. } => {
            format!("Created the MCP server {}", quoted(&format!("{name}.json")))
        }
        Mutation::RenameCapability { name, .. } => match &workspace_label {
            Some((kind, _)) => format!("Renamed the {} to {}", kind.word(), quoted(name)),
            None => format!("Renamed to {}", quoted(name)),
        },
        Mutation::DeleteCapability { .. } => labelled("Deleted"),
        Mutation::SetCodeText { .. } => match &workspace_label {
            Some((_, name)) => format!("Edited {}", quoted(name)),
            None => "Edited a file".into(),
        },
        Mutation::SetSkillDescription { .. } => labelled("Described"),
        Mutation::TakeOver {
            host,
            instructions,
            skills,
            mcp_servers,
        } => take_over_title(host, instructions, skills, mcp_servers),
        _ => String::new(),
    }
}

pub(crate) fn item_of(mutation: &Mutation) -> Option<CapabilityRef> {
    match mutation {
        Mutation::RenameCapability { item, .. } | Mutation::DeleteCapability { item } => {
            Some(item.clone())
        }
        Mutation::SetCodeText { code, .. } => Some(CapabilityRef::Code(code.clone())),
        Mutation::SetSkillDescription { skill, .. } => Some(CapabilityRef::Page(skill.clone())),
        _ => None,
    }
}
