use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Deref;

use automerge::{AutoCommit, Change, ChangeHash, ObjId, ReadDoc};

use crate::copies::{Heads, Held, fields};

const ASKED: usize = 4;
const MANY: usize = 200;

#[derive(Default)]
struct Known {
    whole: bool,
    fields: HashMap<String, Option<Held>>,
}

pub(crate) struct Reader<'a> {
    doc: &'a AutoCommit,
    times: [Heads<'a>; 3],
    asked: usize,
    known: RefCell<[HashMap<ObjId, Known>; 3]>,
}

impl Deref for Reader<'_> {
    type Target = AutoCommit;

    fn deref(&self) -> &AutoCommit {
        self.doc
    }
}

pub(crate) fn held(doc: &AutoCommit, map: &ObjId, key: &str, heads: Heads) -> Option<Held> {
    let found = match heads {
        Some(heads) => doc.get_at(map, key, heads),
        None => doc.get(map, key),
    };
    let (value, id) = found.ok().flatten()?;
    Some(match value {
        automerge::Value::Object(kind) => Held::Object(kind, id),
        automerge::Value::Scalar(value) => Held::Scalar(value.into_owned()),
    })
}

impl<'a> Reader<'a> {
    pub(crate) fn new(
        doc: &'a AutoCommit,
        changes: &[Change],
        before: &'a [ChangeHash],
        after: &'a [ChangeHash],
    ) -> Self {
        let written: usize = changes.iter().map(Change::len).sum();
        Self {
            doc,
            asked: if written > MANY { 0 } else { ASKED },
            times: [None, Some(before), Some(after)],
            known: RefCell::default(),
        }
    }

    pub(crate) fn held(&self, map: &ObjId, key: &str, heads: Heads) -> Option<Held> {
        let Some(time) = self.times.iter().position(|time| *time == heads) else {
            return held(self.doc, map, key, heads);
        };
        let maps = &mut self.known.borrow_mut()[time];
        if !maps.contains_key(map) {
            maps.insert(map.clone(), Known::default());
        }
        let known = maps.get_mut(map)?;
        if let Some(found) = known.fields.get(key) {
            return found.clone();
        }
        if !known.whole && known.fields.len() >= self.asked {
            let all = fields(self.doc, map, heads).into_iter();
            known.fields = all.map(|(key, held)| (key, Some(held))).collect();
            known.whole = true;
            return known.fields.get(key).cloned().flatten();
        }
        if known.whole {
            return None;
        }
        let found = held(self.doc, map, key, heads);
        known.fields.insert(key.to_owned(), found.clone());
        found
    }
}
