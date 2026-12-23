use std::collections::{BTreeMap, BTreeSet};

use automerge::transaction::Transactable;
use automerge::{ROOT, ReadDoc};

use crate::capability::{CODES, CapabilityRef, Content, Kind};
use crate::model::{self, PAGES};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{ActionId, BlockId, Document, Error, PageId};

const TAKE_OVER: &str = "take-over/";
const WITHIN: char = '/';

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CapabilityKind {
    Instruction,
    Skill,
    McpServer,
}

pub type CapabilityName = (CapabilityKind, String);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SentCapabilities {
    pub items: BTreeMap<CapabilityName, Option<String>>,
    pub own: BTreeSet<String>,
    pub taken: BTreeMap<String, CapabilityName>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForHost {
    pub leave: BTreeSet<CapabilityName>,
    pub sent: SentCapabilities,
}

fn name_of(kind: Kind, stored: &str) -> Option<CapabilityName> {
    let shown = match kind {
        Kind::Instruction => CapabilityKind::Instruction,
        Kind::Skill => CapabilityKind::Skill,
        Kind::McpServer => CapabilityKind::McpServer,
        Kind::File => return None,
    };
    Some((shown, kind.shown_name(stored).to_owned()))
}

impl<S: Store> Workspace<S> {
    pub(crate) fn item_ids(&mut self) -> Result<BTreeMap<CapabilityName, CapabilityRef>, Error> {
        let content = self.content()?;
        let items = content.items.iter();
        let named =
            items.filter_map(|held| Some((name_of(held.kind, &held.name)?, held.id.clone())));
        Ok(named.collect())
    }

    pub(crate) fn stamp_take_overs(
        &mut self,
        items: &[String],
        action: &ActionId,
    ) -> Result<(), Error> {
        if items.is_empty() {
            return Ok(());
        }
        let (doc, _) = self.catalog_doc()?;
        for item in items {
            doc.put(ROOT, format!("{TAKE_OVER}{action}{WITHIN}{item}"), true)?;
        }
        Ok(())
    }

    pub(crate) fn take_overs(
        &mut self,
        content: &Content,
    ) -> Result<BTreeMap<String, CapabilityName>, Error> {
        let doc = self.doc(&Document::Area(content.area.clone()))?;
        let within = TAKE_OVER.to_owned()..=format!("{TAKE_OVER}{}", char::MAX);
        let kept: Vec<String> = doc
            .map_range(ROOT, within)
            .map(|entry| entry.key[TAKE_OVER.len()..].to_owned())
            .collect();
        let mut found = BTreeMap::new();
        for take_over in kept {
            let Some((_, item)) = take_over.split_once(WITHIN) else {
                continue;
            };
            let live = content.items.iter().find(|held| held.id.as_str() == item);
            let name = match live {
                Some(held) => name_of(held.kind, &held.name),
                None => self.deleted_name(content, item)?,
            };
            found.extend(name.map(|name| (take_over, name)));
        }
        Ok(found)
    }

    fn deleted_name(
        &mut self,
        content: &Content,
        item: &str,
    ) -> Result<Option<CapabilityName>, Error> {
        let page = CapabilityRef::Page(PageId::stored(item));
        let label = match self.capability_label(&page)? {
            Some(label) => Some(label),
            None => self.capability_label(&CapabilityRef::Code(BlockId::stored(item)))?,
        };
        let mut items = content.items.iter();
        let unused = label
            .filter(|(kind, stored)| !items.any(|held| held.kind == *kind && held.name == *stored));
        Ok(unused.and_then(|(kind, stored)| name_of(kind, &stored)))
    }

    pub fn capabilities_for_host(
        &mut self,
        held: &BTreeSet<CapabilityName>,
        sent: &SentCapabilities,
        sending: &SentCapabilities,
        overwritten: &BTreeSet<CapabilityName>,
    ) -> Result<ForHost, Error> {
        let area = self.content()?.area;
        let doc = self.doc(&Document::Area(area))?;
        let read: BTreeSet<&str> = (sending.items.values().flatten())
            .map(String::as_str)
            .collect();
        let gone = |id: &str| {
            !read.contains(id)
                && [PAGES, CODES].into_iter().all(|map| {
                    model::child(doc, &ROOT, map)
                        .and_then(|items| model::child(doc, &items, id))
                        .is_none_or(|item| model::is_undone(doc, &item))
                })
        };
        let undone = |before: &Option<String>| {
            (before.as_deref()).is_some_and(|id| sent.own.contains(id) && gone(id))
        };
        let mut plan = ForHost::default();
        plan.sent.items.clone_from(&sending.items);
        plan.sent.own = (sent.own.iter()).filter(|id| !gone(id)).cloned().collect();
        for name in held {
            let before = sent.items.get(name);
            if !before.is_none_or(undone) {
                continue;
            }
            let id = sending.items.get(name);
            plan.sent.own.extend(id.cloned().flatten());
            if id.is_none() || before.is_some() {
                plan.leave.insert(name.clone());
            }
        }
        for (take_over, name) in &sent.taken {
            let stamp = format!("{TAKE_OVER}{take_over}");
            if sending.taken.contains_key(take_over) || doc.get(ROOT, stamp)?.is_some() {
                plan.sent.taken.insert(take_over.clone(), name.clone());
                continue;
            }
            let there = sent.items.get(name).and_then(Option::as_deref);
            let item = take_over.split_once(WITHIN).map(|(_, item)| item);
            if there.is_none() || there == item {
                plan.leave.insert(name.clone());
                let id = sending.items.get(name);
                plan.sent.own.extend(id.cloned().flatten());
            }
        }
        plan.sent.taken.extend(sending.taken.clone());
        plan.sent
            .taken
            .retain(|_, name| !overwritten.contains(name));
        plan.leave.retain(|name| !overwritten.contains(name));
        Ok(plan)
    }
}
