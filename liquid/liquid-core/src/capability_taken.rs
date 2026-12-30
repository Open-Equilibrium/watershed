use std::collections::{BTreeMap, BTreeSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ROOT};
use serde::{Deserialize, Serialize};

use crate::capability::Kind;
use crate::capability_rules::{MAX_NAME, check_label, refused};
use crate::capability_set::{DEFAULT_SET, SETS, add_set, default_set, holds, members, switch};
use crate::capability_transfer::{Items, Skills};
use crate::model::{self, NAME};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    Actor, Applied, BlockId, CapabilityName, Document, Error, Mutation, Origin, PageId, Request,
    SetId,
};

const MAX_HOST: usize = 24;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakenSet {
    pub id: SetId,
    pub name: String,
    pub skills: BTreeSet<String>,
    pub servers: BTreeSet<String>,
    #[serde(default, alias = "tools", deserialize_with = "previously_limited")]
    pub switched_off: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakenSets {
    pub default: Option<SetId>,
    pub sets: Vec<TakenSet>,
    pub skill_ids: BTreeMap<String, PageId>,
    pub server_ids: BTreeMap<String, BlockId>,
}

fn previously_limited<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<BTreeSet<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Names {
        Now(BTreeSet<String>),
        Earlier(BTreeMap<String, serde_json::Value>),
    }
    Ok(match Names::deserialize(input)? {
        Names::Now(names) => names,
        Names::Earlier(names) => names
            .into_iter()
            .filter_map(|(name, choice)| (choice != "all").then_some(name))
            .collect(),
    })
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
            switched_off: BTreeSet::new(),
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

fn from_host(name: &str, host: &str) -> String {
    let shown: String = host.chars().filter(|c| !c.is_control()).collect();
    let end = match cut_name(&shown, MAX_HOST) {
        "" => return name.to_owned(),
        host => format!(" ({host})"),
    };
    cut_name(name, MAX_NAME - end.len()).to_owned() + &end
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapabilityVersions {
    pub instructions: Items,
    pub skills: Skills,
    pub mcp_servers: Items,
}

fn unlike_shown<T: PartialEq>(
    now: &BTreeMap<String, T>,
    shown: &BTreeMap<String, Option<T>>,
    taken: &BTreeMap<String, Option<T>>,
) -> Vec<String> {
    let still = |name: &String| now.get(name) == shown.get(name).and_then(Option::as_ref);
    taken.keys().filter(|name| !still(name)).cloned().collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakenOver {
    pub applied: Applied,
    pub created: BTreeMap<CapabilityName, String>,
}

impl<S: Store> Workspace<S> {
    pub fn add_sets(
        &mut self,
        actor: Actor,
        host: String,
        items: (Skills, Items),
        sets: TakenSets,
    ) -> Result<TakenOver, Error> {
        let mutation = self.adding_sets(host, items, sets)?;
        self.take_new(actor, mutation)
    }

    pub fn take_all(
        &mut self,
        actor: Actor,
        host: String,
        instructions: Items,
        (skills, mcp_servers): (Skills, Items),
        sets: TakenSets,
    ) -> Result<TakenOver, Error> {
        if !self.item_ids()?.is_empty() {
            return Err(refused(
                "Capabilities already hold instructions, skills or MCP servers.",
            ));
        }
        let take_over = Mutation::TakeOver {
            host,
            instructions,
            skills,
            mcp_servers,
            sets,
        };
        self.take_new(actor, take_over)
    }

    pub fn take_changed(
        &mut self,
        actor: Actor,
        host: String,
        shown: &CapabilityVersions,
        theirs: CapabilityVersions,
    ) -> Result<Applied, Error> {
        let now = self.export_capabilities()?;
        let changed = [
            unlike_shown(&now.instructions, &shown.instructions, &theirs.instructions),
            unlike_shown(&now.skills, &shown.skills, &theirs.skills),
            unlike_shown(&now.mcp_servers, &shown.mcp_servers, &theirs.mcp_servers),
        ]
        .concat();
        if !changed.is_empty() {
            return Err(refused(&format!(
                "Changed in the Workspace since it was shown: {}. Nothing was imported.",
                changed.join(", ")
            )));
        }
        let CapabilityVersions {
            instructions,
            skills,
            mcp_servers,
        } = theirs;
        self.apply(Request {
            actor,
            origin: Origin::Ui,
            mutation: Mutation::TakeOver {
                host,
                instructions,
                skills,
                mcp_servers,
                sets: TakenSets::default(),
            },
        })
    }

    fn take_new(&mut self, actor: Actor, mutation: Mutation) -> Result<TakenOver, Error> {
        let before = self.item_ids()?;
        let applied = self.apply(Request {
            actor,
            origin: Origin::Ui,
            mutation,
        })?;
        let made = self.item_ids()?.into_iter();
        let made = made.filter(|(_, id)| !before.values().any(|held| held == id));
        let created = made.map(|(name, id)| (name, id.as_str().to_owned()));
        Ok(TakenOver {
            applied,
            created: created.collect(),
        })
    }

    fn adding_sets(
        &mut self,
        host: String,
        (mut skills, mut mcp_servers): (Skills, Items),
        mut sets: TakenSets,
    ) -> Result<Mutation, Error> {
        let ids: Vec<String> = sets.sets.iter().map(|set| set.id.to_string()).collect();
        let unknown = self.unknown_sets(&ids)?;
        sets.sets
            .retain(|set| set.is_usable() && unknown.iter().any(|id| id == set.id.as_str()));
        let (doc, _) = self.catalog_doc()?;
        if !model::sorted(doc, SETS.map).is_empty() {
            sets.default = None;
        }
        let content = self.content()?;
        let lacks = |kind, name: &str| content.named(kind, name).is_none();
        let uses = |entries: fn(&TakenSet) -> &BTreeSet<String>, name: &str| {
            sets.sets.iter().any(|set| entries(set).contains(name))
        };
        skills.retain(|name, _| lacks(Kind::Skill, name) && uses(|set| &set.skills, name));
        mcp_servers.retain(|name, _| {
            lacks(Kind::McpServer, name)
                && (uses(|set| &set.servers, name) || uses(|set| &set.switched_off, name))
        });
        Ok(Mutation::TakeOver {
            host,
            instructions: Items::new(),
            skills,
            mcp_servers,
            sets,
        })
    }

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

    pub(crate) fn write_taken_sets(
        &mut self,
        host: &str,
        taken: &TakenSets,
    ) -> Result<bool, Error> {
        let content = self.content()?;
        let (doc, _) = self.catalog_doc()?;
        let mut any = false;
        for set in &taken.sets {
            let Some(held) = take_set(doc, set, host)? else {
                continue;
            };
            let servers = &set.servers | &set.switched_off;
            let entries = [(Kind::Skill, &set.skills), (Kind::McpServer, &servers)];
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
                    if kind == Kind::McpServer && set.switched_off.contains(name) {
                        let map = model::child(doc, &held, key).ok_or(Error::NotFound)?;
                        doc.put(&map, format!("{entry}/"), "off")?;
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

fn take_set(doc: &mut AutoCommit, set: &TakenSet, host: &str) -> Result<Option<ObjId>, Error> {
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
    let sets = model::top(doc, SETS.map)?;
    if model::child(doc, &sets, id).is_some() {
        doc.delete(&sets, id)?;
    }
    let clashes = |name: &str| names.contains(name);
    let name = if clashes(&set.name.to_lowercase()) {
        unlike(&from_host(&set.name, host), MAX_NAME, clashes)
    } else {
        set.name.clone()
    };
    add_set(doc, &set.id, &name).map(Some)
}
