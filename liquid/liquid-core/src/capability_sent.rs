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

    fn map(self) -> &'static str {
        match self {
            Self::Instruction | Self::Skill => PAGES,
            Self::McpServer => CODES,
        }
    }
}

pub type CapabilityName = (CapabilityKind, String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentCapability {
    pub id: Option<String>,
    pub own: bool,
}

pub type SentCapabilities = BTreeMap<CapabilityName, SentCapability>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForHost {
    pub keep: BTreeSet<CapabilityName>,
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
        let undone = |kind: CapabilityKind, id: &str| {
            model::child(doc, &ROOT, kind.map())
                .and_then(|items| model::child(doc, &items, id))
                .is_none()
        };
        let mut plan = ForHost::default();
        for name in held.difference(sending) {
            let before = sent.get(name);
            let removed = before.is_some_and(|before| {
                !before.own || !(before.id.as_deref()).is_some_and(|id| undone(name.0, id))
            });
            if !removed {
                plan.keep.insert(name.clone());
                plan.sent
                    .extend(before.map(|before| (name.clone(), before.clone())));
            }
        }
        for name in sending {
            let id = (content.named(name.0.kind(), &name.1)).map(|item| item.as_str().to_owned());
            let own = id.is_some()
                && match sent.get(name) {
                    Some(before) => before.own,
                    None if held.contains(name) => true,
                    None => (sent.iter()).any(|((kind, _), before)| {
                        *kind == name.0 && before.id == id && before.own
                    }),
                };
            plan.sent.insert(name.clone(), SentCapability { id, own });
        }
        Ok(plan)
    }
}
