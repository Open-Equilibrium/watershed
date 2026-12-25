use automerge::{AutoCommit, ObjId, ROOT, ReadDoc, ValueRef};

use crate::model::{self, BLOCKS, KIND, TABLE, VIEWS};
use crate::{BlockKind, Error, conversation, drawing, tab};

pub(crate) const NAMES: [&str; 3] = [drawing::ELEMENTS, conversation::SEEN, tab::TABS];

fn entries(doc: &AutoCommit, map: &str) -> Vec<(String, ObjId)> {
    model::child(doc, &ROOT, map).map_or_else(Vec::new, |map| {
        doc.map_range(&map, ..)
            .filter(|item| matches!(item.value, ValueRef::Object(_)))
            .map(|item| (item.key.to_string(), item.id()))
            .collect()
    })
}

pub(crate) fn complete(doc: &mut AutoCommit) -> Result<bool, Error> {
    let mut changed = false;
    for (_, block) in entries(doc, BLOCKS) {
        changed |= match BlockKind::of(model::string(doc, &block, KIND).as_deref()) {
            BlockKind::Media => drawing::begin(doc, &block)?,
            BlockKind::Conversation => conversation::begin(doc, &block)?,
            _ => false,
        };
    }
    for (id, view) in entries(doc, VIEWS) {
        if model::string(doc, &view, TABLE).is_some()
            && model::child(doc, &view, tab::TABS).is_none()
        {
            tab::keep(doc, &view, &id)?;
            changed = true;
        }
        changed |= tab::list_sorts_and_filters(doc, &view)?;
    }
    Ok(changed)
}
