use std::collections::{BTreeMap, BTreeSet};

use automerge::ROOT;

use crate::capability::{CODES, Kind};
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

impl CapabilityKind {
    fn kind(self) -> Kind {
        match self {
            Self::Instruction => Kind::Instruction,
            Self::Skill => Kind::Skill,
            Self::McpServer => Kind::McpServer,
        }
    }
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

impl<S: Store> Workspace<S> {
    pub fn capabilities_for_host(
        &mut self,
        held: &BTreeSet<CapabilityName>,
        sent: &SentCapabilities,
        sending: &BTreeSet<CapabilityName>,
    ) -> Result<ForHost, Error> {
        let content = self.content()?;
        let doc = self.doc(&Document::Area(content.area.clone()))?;
        let gone = |id: &str| {
            [PAGES, CODES].into_iter().all(|map| {
                model::child(doc, &ROOT, map)
                    .and_then(|items| model::child(doc, &items, id))
                    .is_none()
            })
        };
        let undone = |before: &Option<String>| {
            (before.as_deref()).is_some_and(|id| sent.own.contains(id) && gone(id))
        };
        let mut plan = ForHost::default();
        plan.sent.own = (sent.own.iter()).filter(|id| !gone(id)).cloned().collect();
        for name in held.union(sending) {
            let before = sent.items.get(name);
            let left = held.contains(name) && before.is_none_or(undone);
            if !sending.contains(name) {
                if left {
                    plan.leave.insert(name.clone());
                }
                continue;
            }
            let Some(id) = content.named(name.0.kind(), &name.1) else {
                if let Some(before) = before {
                    plan.sent.items.insert(name.clone(), before.clone());
                    plan.sent
                        .own
                        .extend(before.clone().filter(|id| sent.own.contains(id)));
                }
                continue;
            };
            if left {
                plan.sent.own.insert(id.as_str().to_owned());
                if before.is_some() {
                    plan.leave.insert(name.clone());
                }
            }
            (plan.sent.items).insert(name.clone(), Some(id.as_str().to_owned()));
        }
        Ok(plan)
    }
}
