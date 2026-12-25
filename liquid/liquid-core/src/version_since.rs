use std::collections::HashSet;

use automerge::{AutoCommit, ChangeHash, ObjId, ROOT, ReadDoc};

use crate::model::{self, BLOCKS};
use crate::patch;

pub(crate) struct Since {
    now: AutoCommit,
    touched: HashSet<ObjId>,
}

impl Since {
    pub(crate) fn of(doc: &AutoCommit, heads: &[ChangeHash]) -> Self {
        let mut now = doc.clone();
        let changes = now.get_changes(heads);
        let operations = changes.iter().flat_map(|change| change.decode().operations);
        let written: HashSet<ObjId> = operations
            .map(|operation| patch::object(&operation.obj))
            .collect();
        let mut touched = HashSet::new();
        for object in written {
            let holder = now.parents(&object).into_iter().flatten().next();
            touched.extend(holder.map(|holder| holder.obj));
            touched.insert(object);
        }
        Self { now, touched }
    }

    pub(crate) fn stands(&self, text: &ObjId) -> bool {
        !self.touched.contains(text)
    }

    pub(crate) fn section_object(&self, then: &AutoCommit, block: &str) -> Option<ObjId> {
        let blocks = model::child(&self.now, &ROOT, BLOCKS);
        let entry = blocks.and_then(|blocks| model::child(&self.now, &blocks, block));
        let stands = entry.is_some_and(|entry| self.stands(&entry));
        model::section_object(if stands { &self.now } else { then }, block)
    }

    pub(crate) fn reader<'a>(&'a self, then: &'a AutoCommit, text: &ObjId) -> &'a AutoCommit {
        match self.stands(text) {
            true => &self.now,
            false => then,
        }
    }
}
