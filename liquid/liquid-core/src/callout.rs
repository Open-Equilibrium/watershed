use std::collections::{HashMap, hash_map::Entry};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId};
use serde::{Deserialize, Serialize};

use crate::{CalloutId, Error, Paragraph, model};

pub(crate) const CALLOUT: &str = "callout";

stored_words::stored_words! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum CalloutKind {
        Note = "note",
        Tip = "tip",
        Important = "important",
        Warning = "warning",
        Caution = "caution",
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
        format!("{}:{}", self.kind.word(), self.id)
    }

    pub(crate) fn below(above: Option<&Paragraph>, stored: Option<&str>) -> Option<Self> {
        let (name, id) = stored?.split_once(':')?;
        let kind = CalloutKind::of(name)?;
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
