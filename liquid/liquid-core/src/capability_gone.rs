use std::collections::{BTreeMap, BTreeSet, HashSet};

use automerge::{ROOT, ReadDoc};

use crate::capability::{CAPABILITY, CODES, CapabilityRef, Kind};
use crate::model::{self, NAME, PAGES, PARENT, TITLE};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{ActionId, BlockId, Document, Error, Mutation, Operation, PageId};

const ACTIONS_READ: usize = 256;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapabilityNames {
    pub instructions: BTreeSet<String>,
    pub skills: BTreeSet<String>,
    pub mcp_servers: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GoneCapabilities {
    pub removed: CapabilityNames,
    pub undone: CapabilityNames,
}

type Named = (Kind, String);

impl FromIterator<Named> for CapabilityNames {
    fn from_iter<T: IntoIterator<Item = Named>>(names: T) -> Self {
        let mut all = Self::default();
        for (kind, name) in names {
            match kind {
                Kind::Instruction => all.instructions.insert(name),
                Kind::Skill => all.skills.insert(name),
                Kind::McpServer => all.mcp_servers.insert(name),
                Kind::File => false,
            };
        }
        all
    }
}

fn given<T>(kind: Kind, items: &BTreeMap<String, Option<T>>) -> impl Iterator<Item = Named> {
    let given = items.iter().filter(|(_, item)| item.is_some());
    given.map(move |(name, _)| (kind, name.clone()))
}

fn taken(mutation: &Mutation) -> Vec<Named> {
    let Mutation::TakeOver {
        instructions,
        skills,
        mcp_servers,
        ..
    } = mutation
    else {
        return Vec::new();
    };
    given(Kind::Instruction, instructions)
        .chain(given(Kind::Skill, skills))
        .chain(given(Kind::McpServer, mcp_servers))
        .collect()
}

impl<S: Store> Workspace<S> {
    fn deleted_capabilities(&mut self) -> Result<BTreeMap<String, Named>, Error> {
        let (doc, _) = self.catalog_doc()?;
        let mut pages = BTreeMap::new();
        let mut codes = Vec::new();
        for map in [PAGES, CODES] {
            let Some(top) = model::child(doc, &ROOT, map) else {
                continue;
            };
            for id in doc.keys(&top).collect::<Vec<_>>() {
                let Some(entry) = model::child(doc, &top, &id) else {
                    continue;
                };
                if !model::deleted(doc, &entry) || model::string(doc, &entry, PARENT).is_some() {
                    continue;
                }
                if map == CODES {
                    codes.push(id);
                    continue;
                }
                let mark = model::string(doc, &entry, CAPABILITY);
                let item = CapabilityRef::Page(PageId::stored(&id));
                let name = model::string(doc, &entry, TITLE).unwrap_or_default();
                pages.insert(id, (Kind::of(&item, mark.as_deref(), false), name));
            }
        }
        for id in codes {
            let doc = self.doc(&Document::Code(BlockId::stored(&id)))?;
            let name = model::string(doc, &ROOT, NAME).unwrap_or_default();
            let name = Kind::McpServer.shown_name(&name).to_owned();
            pages.insert(id, (Kind::McpServer, name));
        }
        Ok(pages)
    }

    pub fn gone_capabilities(&mut self) -> Result<GoneCapabilities, Error> {
        let area = Document::Area(self.capabilities_area()?.ok_or(Error::NotFound)?);
        let deleted = self.deleted_capabilities()?;
        let mut reverted: HashSet<ActionId> = HashSet::new();
        let mut undone: BTreeMap<Named, bool> = BTreeMap::new();
        for action in self.store.history_of(&[area], None, ACTIONS_READ)? {
            let live = !reverted.contains(&action.id);
            match action.operation {
                Operation::Revert { reverted: ids, .. } if live => reverted.extend(ids),
                Operation::Mutation(Mutation::DeleteCapability { item }) if live => {
                    if let Some(name) = deleted.get(item.as_str()) {
                        undone.entry(name.clone()).or_insert(false);
                    }
                }
                Operation::Mutation(mutation) if !live => {
                    for name in taken(&mutation) {
                        undone.entry(name).or_insert(true);
                    }
                }
                _ => {}
            }
        }
        let content = self.content()?;
        let gone = |(kind, name): &Named| content.named(*kind, name).is_none();
        let is_undone = |name: &Named| undone.get(name) == Some(&true);
        Ok(GoneCapabilities {
            removed: (deleted.into_values())
                .filter(|name| gone(name) && !is_undone(name))
                .collect(),
            undone: (undone.keys())
                .filter(|name| gone(name) && is_undone(name))
                .cloned()
                .collect(),
        })
    }
}
