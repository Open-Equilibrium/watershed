use std::collections::BTreeMap;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ROOT, ReadDoc};
pub use capability_rules::CapabilitySet as ExportedSet;
use capability_rules::{MAX_NAME, MAX_TOOLS, is_tool_name};

use crate::capability::{CapabilityEdit, CapabilityRef, Content, Kind};
use crate::capability_named::Named;
use crate::capability_taken::{cut_name, unlike};
use crate::capability_tools::{choice, choose};
use crate::model::{self, NAME};
use crate::root_map;
use crate::store::{Store, Write};
use crate::workspace::{Workspace, Written};
use crate::{BlockId, Changed, Created, Document, Error, PageId, SetId, ToolChoice};

pub(crate) const DEFAULT_SET: &str = "default-set";
const SKILLS: &str = "skills";
pub(crate) const SERVERS: &str = "servers";
const EVERYDAY: &str = "Everyday";
const STARTED: &str = "started";

pub(crate) const SETS: Named = Named {
    map: "sets",
    word: "capability set",
    most: 64,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilitySet {
    pub id: SetId,
    pub name: String,
    pub skills: Vec<PageId>,
    pub servers: Vec<BlockId>,
    pub tools: BTreeMap<BlockId, ToolChoice>,
    pub edited: Option<CapabilityEdit>,
}

pub(crate) fn members(kind: Kind) -> Result<&'static str, Error> {
    match kind {
        Kind::Skill => Ok(SKILLS),
        Kind::McpServer => Ok(SERVERS),
        Kind::Instruction | Kind::File => Err(Error::WrongKind),
    }
}

pub(crate) fn holds(doc: &AutoCommit, set: &ObjId, key: &str, id: &str) -> bool {
    model::child(doc, set, key).is_some_and(|members| matches!(doc.get(&members, id), Ok(Some(_))))
}

pub(crate) fn switch(
    doc: &mut AutoCommit,
    set: &ObjId,
    key: &str,
    id: &str,
    on: bool,
) -> Result<(), Error> {
    if holds(doc, set, key, id) == on {
        return Ok(());
    }
    let members = model::child(doc, set, key).ok_or(Error::NotFound)?;
    if on {
        doc.put(&members, id, true)?;
    } else {
        doc.delete(&members, id)?;
    }
    Ok(())
}

pub(crate) fn add_set(doc: &mut AutoCommit, id: &SetId, name: &str) -> Result<ObjId, Error> {
    let set = SETS.add(doc, id.as_str(), name, &[])?;
    for key in [SKILLS, SERVERS] {
        doc.put_object(&set, key, ObjType::Map)?;
    }
    Ok(set)
}

fn everyday(doc: &mut AutoCommit, content: &Content) -> Result<(), Error> {
    let mut entries = Vec::new();
    for held in &content.items {
        if let Ok(key) = members(held.kind) {
            entries.push((key, held.id.as_str()));
        }
    }
    if entries.is_empty() {
        return Ok(());
    }
    let id = SetId::stored(content.area.as_str());
    let sets = model::top(doc, SETS.map)?;
    if model::child(doc, &sets, id.as_str()).is_some_and(|set| model::is_undone(doc, &set)) {
        doc.delete(&sets, id.as_str())?;
    }
    let set = add_set(doc, &id, EVERYDAY)?;
    for (key, entry) in entries {
        switch(doc, &set, key, entry, true)?;
    }
    Ok(doc.put(ROOT, DEFAULT_SET, id.as_str())?)
}

pub(crate) fn leave_sets(doc: &mut AutoCommit, id: &str) -> Result<(), Error> {
    for set in model::sorted(doc, SETS.map) {
        let set = SETS.find(doc, &set.id)?;
        for key in [SKILLS, SERVERS] {
            switch(doc, &set, key, id, false)?;
        }
        choose(doc, &set, id, &ToolChoice::All)?;
    }
    Ok(())
}

pub(crate) fn sets(doc: &AutoCommit, content: &Content) -> Vec<CapabilitySet> {
    let mut found = Vec::new();
    for entry in model::sorted(doc, SETS.map) {
        let Ok(set) = SETS.find(doc, &entry.id) else {
            continue;
        };
        let on = |kind, key| {
            let mut held = content.of_kind(kind);
            held.retain(|held| holds(doc, &set, key, held.id.as_str()));
            held.into_iter()
        };
        let servers: Vec<BlockId> = on(Kind::McpServer, SERVERS)
            .filter_map(|held| held.id.code().ok().cloned())
            .collect();
        let limit = |server: &BlockId| {
            let choice = choice(doc, &set, server.as_str());
            (choice != ToolChoice::All).then(|| (server.clone(), choice))
        };
        found.push(CapabilitySet {
            id: SetId::stored(&entry.id),
            name: entry.get(NAME).unwrap_or_default().to_owned(),
            skills: on(Kind::Skill, SKILLS)
                .filter_map(|held| held.id.page().ok().cloned())
                .collect(),
            tools: servers.iter().filter_map(limit).collect(),
            servers,
            edited: None,
        });
    }
    found
}

pub(crate) fn default_set(doc: &AutoCommit) -> Option<SetId> {
    let id = model::string(doc, &ROOT, DEFAULT_SET)?;
    SETS.find(doc, &id).ok().map(|_| SetId::stored(&id))
}

pub(crate) fn started(doc: &AutoCommit) -> bool {
    matches!(doc.get(ROOT, STARTED), Ok(Some(_)))
}

fn sent_name(name: &str) -> String {
    let shown = |c: &char| !visible_text::hides_in_name(*c);
    let plain: String = name.chars().filter(shown).collect();
    match cut_name(plain.trim(), MAX_NAME) {
        "" => "Set".to_owned(),
        name => name.to_owned(),
    }
}

fn sent_choice(choice: ToolChoice) -> ToolChoice {
    let ToolChoice::Selected(tools) = choice else {
        return choice;
    };
    let mut tools: Vec<_> = tools.into_iter().collect();
    tools.retain(|(tool, _)| is_tool_name(tool));
    tools.sort_by_key(|(_, on)| !on);
    tools.truncate(MAX_TOOLS);
    ToolChoice::Selected(tools.into_iter().collect())
}

pub(crate) fn as_sent(sets: impl Iterator<Item = ExportedSet>) -> Vec<ExportedSet> {
    let mut sent: Vec<ExportedSet> = Vec::new();
    for mut set in sets {
        let taken = |name: &str| sent.iter().any(|set| set.name.to_lowercase() == name);
        set.name = unlike(&sent_name(&set.name), MAX_NAME, taken);
        let tools = set.tools.into_iter();
        set.tools = tools
            .map(|(server, choice)| (server, sent_choice(choice)))
            .collect();
        sent.push(set);
    }
    sent
}

pub(crate) fn exported_sets(doc: &AutoCommit, content: &Content) -> Vec<ExportedSet> {
    let named = |id: &CapabilityRef| {
        let held = content.items.iter().find(|held| held.id == *id);
        held.map(|held| held.kind.shown_name(&held.name).to_owned())
    };
    let sets = sets(doc, content).into_iter();
    as_sent(sets.map(|set| {
        ExportedSet {
            id: set.id.to_string(),
            name: set.name,
            skills: (set.skills.into_iter())
                .filter_map(|page| named(&CapabilityRef::Page(page)))
                .collect(),
            servers: (set.servers.into_iter())
                .filter_map(|code| named(&CapabilityRef::Code(code)))
                .collect(),
            tools: (set.tools.into_iter())
                .filter_map(|(code, choice)| Some((named(&CapabilityRef::Code(code))?, choice)))
                .collect(),
        }
    }))
}

fn known_sets(doc: &AutoCommit) -> impl Iterator<Item = String> {
    let sets = model::children(doc, SETS.map).into_iter();
    sets.filter(|(_, set)| !model::is_undone(doc, set))
        .map(|(id, _)| id)
}

impl<S: Store> Workspace<S> {
    pub(crate) fn migrate_sets(&mut self) -> Result<(), Error> {
        let Some(area) = self.capabilities_area()? else {
            return Ok(());
        };
        let document = Document::Area(area);
        let content = self.content()?;
        let doc = self.doc(&document)?;
        let sets = model::top(doc, SETS.map)?;
        let made_here = doc.get(&sets, content.area.as_str())?.is_some();
        if made_here || !root_map::is_shared(doc, SETS.map) {
            return Ok(());
        }
        let made = everyday(doc, &content);
        let snapshot = doc.save();
        self.docs.remove(&document);
        made?;
        self.store.migrate(&[Write::Replace { document, snapshot }])
    }

    pub(crate) fn never_had_a_set(&mut self) -> Result<bool, Error> {
        let content = self.content()?;
        let doc = self.doc(&Document::Area(content.area))?;
        Ok(content.items.is_empty() && known_sets(doc).next().is_none())
    }

    pub fn capabilities_untouched(&mut self) -> Result<bool, Error> {
        let area = self.capabilities_area()?.ok_or(Error::NotFound)?;
        let history = self.store.history_of(&[Document::Area(area)], None, 2)?;
        Ok(history.len() < 2 && self.never_had_a_set()?)
    }

    pub fn unknown_sets(&mut self, ids: &[String]) -> Result<Vec<String>, Error> {
        let (doc, _) = self.catalog_doc()?;
        let known: Vec<String> = known_sets(doc).collect();
        Ok(ids
            .iter()
            .filter(|id| !known.contains(id))
            .cloned()
            .collect())
    }

    pub(crate) fn write_start_capabilities(&mut self) -> Result<Written, Error> {
        if !self.content()?.items.is_empty() {
            return Err(Error::NoChange);
        }
        let (doc, written) = self.catalog_doc()?;
        if !started(doc) {
            doc.put(ROOT, STARTED, true)?;
        }
        Ok(written)
    }

    pub(crate) fn write_everyday(&mut self) -> Result<(), Error> {
        let content = self.content()?;
        everyday(self.doc(&Document::Area(content.area.clone()))?, &content)
    }

    pub(crate) fn catalog_doc(&mut self) -> Result<(&mut AutoCommit, Written), Error> {
        let area = self.capabilities_area()?.ok_or(Error::NotFound)?;
        let document = Document::Area(area);
        let written = Written::new(document.clone(), Changed::Capabilities);
        Ok((self.doc(&document)?, written))
    }

    pub(crate) fn write_create_set(&mut self, name: &str, id: &SetId) -> Result<Written, Error> {
        let (doc, mut written) = self.catalog_doc()?;
        add_set(doc, id, name)?;
        written.created = Some(Created::Set(id.clone()));
        Ok(written)
    }

    pub(crate) fn write_rename_set(&mut self, set: &SetId, name: &str) -> Result<Written, Error> {
        let (doc, written) = self.catalog_doc()?;
        SETS.rename(doc, set.as_str(), name)?;
        Ok(written)
    }

    pub(crate) fn write_delete_set(&mut self, set: &SetId) -> Result<Written, Error> {
        let (doc, written) = self.catalog_doc()?;
        if default_set(doc).as_ref() == Some(set) {
            doc.delete(ROOT, DEFAULT_SET)?;
        }
        SETS.delete(doc, set.as_str())?;
        Ok(written)
    }

    pub(crate) fn write_switch_set_entry(
        &mut self,
        set: &SetId,
        entry: &CapabilityRef,
        on: bool,
    ) -> Result<Written, Error> {
        let key = members(self.content()?.find(entry)?.kind)?;
        let (doc, written) = self.catalog_doc()?;
        let set = SETS.find(doc, set.as_str())?;
        switch(doc, &set, key, entry.as_str(), on)?;
        Ok(written)
    }

    pub(crate) fn write_set_tools(
        &mut self,
        set: &SetId,
        server: &BlockId,
        tools: &ToolChoice,
    ) -> Result<Written, Error> {
        let (doc, written) = self.catalog_doc()?;
        let set = SETS.find(doc, set.as_str())?;
        if !holds(doc, &set, SERVERS, server.as_str()) {
            return Err(Error::NotFound);
        }
        choose(doc, &set, server.as_str(), tools)?;
        Ok(written)
    }

    pub(crate) fn write_default_set(&mut self, set: Option<&SetId>) -> Result<Written, Error> {
        let (doc, written) = self.catalog_doc()?;
        match set {
            Some(set) => {
                SETS.find(doc, set.as_str())?;
                doc.put(ROOT, DEFAULT_SET, set.as_str())?;
            }
            None if doc.get(ROOT, DEFAULT_SET)?.is_some() => doc.delete(ROOT, DEFAULT_SET)?,
            None => {}
        }
        Ok(written)
    }
}
