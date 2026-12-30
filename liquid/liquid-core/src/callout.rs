use std::collections::{HashMap, hash_map::Entry};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId};
use serde::{Deserialize, Serialize};

use crate::{CalloutId, Error, Paragraph, model};

pub(crate) const CALLOUT: &str = "callout";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CalloutKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

const NAMES: [(CalloutKind, &str); 5] = [
    (CalloutKind::Note, "note"),
    (CalloutKind::Tip, "tip"),
    (CalloutKind::Important, "important"),
    (CalloutKind::Warning, "warning"),
    (CalloutKind::Caution, "caution"),
];

impl CalloutKind {
    pub(crate) fn name(self) -> &'static str {
        let named = NAMES.iter().find(|(kind, _)| *kind == self);
        named.map_or("", |(_, name)| name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Callout {
    pub kind: CalloutKind,
    pub id: CalloutId,
}

impl Callout {
    pub(crate) fn resolve<'a>(
        &'a self,
        ids: &mut HashMap<&'a CalloutId, CalloutId>,
        keep: impl FnOnce() -> Option<CalloutId>,
    ) -> Result<Self, Error> {
        let id = match ids.entry(&self.id) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => new.insert(keep().map_or_else(CalloutId::new, Ok)?),
        };
        let (kind, id) = (self.kind, id.clone());
        Ok(Self { kind, id })
    }

    pub(crate) fn stored(&self) -> String {
        format!("{}:{}", self.kind.name(), self.id)
    }

    pub(crate) fn below(above: Option<&Paragraph>, stored: Option<&str>) -> Option<Self> {
        let (name, id) = stored?.split_once(':')?;
        let (kind, _) = *NAMES.iter().find(|(_, known)| *known == name)?;
        let id = CalloutId::parse(id)?;
        let above = above.and_then(|above| above.callout.as_ref());
        let same = above.filter(|above| above.id == id).cloned();
        Some(same.unwrap_or(Self { kind, id }))
    }
}

pub(crate) fn set(doc: &mut AutoCommit, marker: &ObjId, to: Option<String>) -> Result<(), Error> {
    if model::string(doc, marker, CALLOUT) == to {
        return Ok(());
    }
    match to {
        Some(callout) => doc.put(marker, CALLOUT, callout)?,
        None => doc.delete(marker, CALLOUT)?,
    }
    Ok(())
}
