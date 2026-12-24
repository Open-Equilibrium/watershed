use std::cell::RefCell;
use std::collections::HashMap;

use automerge::{AutoCommit, ObjId, ROOT};

use crate::copies::{Heads, Held};
use crate::inverse::{Step, by_key, held};
use crate::inverse_sequence::Aligned;

type Maps = HashMap<String, Option<ObjId>>;

pub(crate) struct Moment<'a> {
    pub(crate) doc: &'a AutoCommit,
    pub(crate) heads: Heads<'a>,
    known: RefCell<HashMap<ObjId, Maps>>,
}

impl<'a> Moment<'a> {
    pub(crate) fn of(doc: &'a AutoCommit, heads: Heads<'a>) -> Self {
        Self {
            doc,
            heads,
            known: RefCell::default(),
        }
    }

    pub(crate) fn held(&self, map: &ObjId, key: &str) -> Option<Held> {
        held(self.doc, map, key, self.heads)
    }

    pub(crate) fn map(&self, map: &ObjId, key: &str) -> Option<ObjId> {
        let mut known = self.known.borrow_mut();
        if let Some(found) = known.get(map).and_then(|maps| maps.get(key)) {
            return found.clone();
        }
        let found = by_key(self.doc, map, key, self.heads);
        let maps = known.entry(map.clone()).or_default();
        maps.insert(key.to_owned(), found.clone());
        found
    }

    pub(crate) fn at(&self, path: &[Step]) -> Option<ObjId> {
        self.walk(path, &HashMap::new())
    }

    pub(crate) fn walk(&self, path: &[Step], aligned: &HashMap<&ObjId, Aligned>) -> Option<ObjId> {
        path.iter().try_fold(ROOT, |map, step| match step {
            Step::Key(key) => self.map(&map, key),
            Step::Item(sequence, item) => {
                let aligned = aligned.get(sequence)?;
                if self.heads.is_some() {
                    aligned.made(item).then(|| item.clone())
                } else {
                    aligned.standing(item).cloned()
                }
            }
        })
    }
}
