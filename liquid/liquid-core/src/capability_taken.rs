use std::collections::{BTreeMap, BTreeSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ROOT};
use serde::{Deserialize, Serialize};

use crate::capability::Kind;
use crate::capability_rules::{MAX_NAME, check_label, refused};
use crate::capability_set::{DEFAULT_SET, SETS, add_set, default_set, holds, members, switch};
use crate::capability_tools::choose;
use crate::model::{self, NAME};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{BlockId, Document, Error, PageId, SetId, ToolChoice};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakenSet {
    pub id: SetId,
    pub name: String,
    pub skills: BTreeSet<String>,
    pub servers: BTreeSet<String>,
    #[serde(default)]
    pub tools: BTreeMap<String, ToolChoice>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakenSets {
    pub default: Option<SetId>,
    pub sets: Vec<TakenSet>,
    pub skill_ids: BTreeMap<String, PageId>,
    pub server_ids: BTreeMap<String, BlockId>,
}

impl TakenSet {
    pub fn is_usable(&self) -> bool {
        check_label(SETS.word, &self.name).is_ok()
    }
}

impl TakenSets {
    pub(crate) fn usable(&self) -> impl Iterator<Item = &TakenSet> {
        self.sets.iter().filter(|set| set.is_usable())
    }

    pub(crate) fn named(self) -> Self {
        let named = |set: TakenSet| TakenSet {
            skills: BTreeSet::new(),
            servers: BTreeSet::new(),
            tools: BTreeMap::new(),
            ..set
        };
        Self {
            sets: self.sets.into_iter().map(named).collect(),
            ..Self::default()
        }
    }
}

pub fn cut_name(name: &str, most: usize) -> &str {
    name[..name.floor_char_boundary(most)].trim()
}

pub fn unlike(name: &str, most: usize, taken: impl Fn(&str) -> bool) -> String {
    let numbered = (2..).map(|number| {
        let end = format!(" {number}");
        cut_name(name, most - end.len()).to_owned() + &end
    });
    std::iter::once(name.to_owned())
        .chain(numbered)
        .find(|name| !taken(&name.to_lowercase()))
        .unwrap_or_default()
}

impl<S: Store> Workspace<S> {
    pub(crate) fn unused<T: Clone>(
        &mut self,
        id: Option<&T>,
        document: fn(T) -> Document,
    ) -> Result<Option<T>, Error> {
        let Some(id) = id else {
            return Ok(None);
        };
        let document = document(id.clone());
        let free = !self.docs.contains_key(&document) && self.store.chunks(&document)?.is_empty();
        Ok(free.then(|| id.clone()))
    }

    pub(crate) fn check_taken_sets(&mut self, taken: &TakenSets) -> Result<(), Error> {
        let (doc, _) = self.catalog_doc()?;
        let mut ids: BTreeSet<String> = model::sorted(doc, SETS.map)
            .into_iter()
            .map(|entry| entry.id)
            .collect();
        ids.extend(taken.usable().map(|set| set.id.to_string()));
        match ids.len().saturating_sub(SETS.most) {
            0 => Ok(()),
            over => Err(refused(&format!(
                "A Workspace has at most {} capability sets; this take-over brings {over} too \
                 many. Nothing was taken over.",
                SETS.most
            ))),
        }
    }

    pub(crate) fn write_taken_sets(&mut self, taken: &TakenSets) -> Result<bool, Error> {
        let content = self.content()?;
        let (doc, _) = self.catalog_doc()?;
        let mut any = false;
        for set in &taken.sets {
            let Some(held) = take_set(doc, set)? else {
                continue;
            };
            let entries = [(Kind::Skill, &set.skills), (Kind::McpServer, &set.servers)];
            for (kind, names) in entries {
                for name in names {
                    let Some(entry) = content.named(kind, name) else {
                        continue;
                    };
                    let (key, entry) = (members(kind)?, entry.as_str());
                    if holds(doc, &held, key, entry) {
                        continue;
                    }
                    switch(doc, &held, key, entry, true)?;
                    if let (Kind::McpServer, Some(choice)) = (kind, set.tools.get(name)) {
                        choose(doc, &held, entry, choice)?;
                    }
                }
            }
            any = true;
        }
        if default_set(doc).is_none()
            && let Some(default) = &taken.default
            && SETS.find(doc, default.as_str()).is_ok()
        {
            doc.put(ROOT, DEFAULT_SET, default.as_str())?;
        }
        Ok(any)
    }
}

fn take_set(doc: &mut AutoCommit, set: &TakenSet) -> Result<Option<ObjId>, Error> {
    let id = set.id.as_str();
    if let Ok(held) = SETS.find(doc, id) {
        return Ok(Some(held));
    }
    let live = model::sorted(doc, SETS.map);
    let names: BTreeSet<String> = (live.iter())
        .filter_map(|entry| Some(entry.get(NAME)?.to_lowercase()))
        .collect();
    if !set.is_usable() {
        return Ok(None);
    }
    let sets = model::ensure_map(doc, SETS.map)?;
    if model::child(doc, &sets, id).is_some() {
        doc.delete(&sets, id)?;
    }
    let name = unlike(&set.name, MAX_NAME, |name| names.contains(name));
    add_set(doc, &set.id, &name).map(Some)
}
