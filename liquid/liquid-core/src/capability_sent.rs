use std::collections::{BTreeMap, BTreeSet};

use automerge::ROOT;

use crate::capability::{CODES, CapabilityRef, Kind};
use crate::model::{self, PAGES};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{Document, Error};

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
        plan.leave.retain(|name| !overwritten.contains(name));
        Ok(plan)
    }
}
