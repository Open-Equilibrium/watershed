use std::cell::RefCell;
use std::collections::HashMap;

use automerge::{AutoCommit, ObjId, ROOT, ReadDoc};

use crate::copies::{Heads, Held, first_fields};
use crate::inverse::Step;
use crate::inverse_sequence::Aligned;

const MANY: usize = 4;
const LARGER: usize = 16;

pub(crate) type Shown = (Option<Held>, bool);

#[derive(Default)]
struct Known {
    asked: usize,
    whole: bool,
    fields: HashMap<String, Shown>,
}

pub(crate) struct Moment<'a> {
    pub(crate) doc: &'a AutoCommit,
    pub(crate) heads: Heads<'a>,
    known: RefCell<HashMap<ObjId, Known>>,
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
        self.shown(map, key).0
    }

    pub(crate) fn shown(&self, map: &ObjId, key: &str) -> Shown {
        let mut known = self.known.borrow_mut();
        if !known.contains_key(map) {
            known.insert(map.clone(), Known::default());
        }
        let Some(known) = known.get_mut(map) else {
            return Shown::default();
        };
        if let Some(found) = known.fields.get(key) {
            return found.clone();
        }
        known.asked += 1;
        if !known.whole && known.asked >= MANY && known.asked.is_power_of_two() {
            let most = known.asked * LARGER;
            let first = first_fields(self.doc, map, self.heads, most);
            known.whole = first.len() < most;
            known.fields.extend(first);
        }
        if known.whole {
            return known.fields.get(key).cloned().unwrap_or_default();
        }
        let found = self.read(map, key);
        known.fields.insert(key.to_owned(), found.clone());
        found
    }

    pub(crate) fn keys(&self, map: &ObjId) -> Vec<String> {
        let mut known = self.known.borrow_mut();
        let known = known.entry(map.clone()).or_default();
        if !known.whole {
            let all = first_fields(self.doc, map, self.heads, usize::MAX);
            known.fields.extend(all);
            known.whole = true;
        }
        let held = known.fields.iter().filter(|(_, (held, _))| held.is_some());
        held.map(|(key, _)| key.clone()).collect()
    }

    fn read(&self, map: &ObjId, key: &str) -> Shown {
        let found = match self.heads {
            Some(heads) => self.doc.get_all_at(map, key, heads),
            None => self.doc.get_all(map, key),
        };
        let mut found = found.unwrap_or_default();
        let several = found.len() > 1;
        let held = found.pop().map(|(value, id)| Held::read(value, id));
        (held, several)
    }

    pub(crate) fn map(&self, map: &ObjId, key: &str) -> Option<ObjId> {
        match self.held(map, key)? {
            Held::Object(_, id) => Some(id),
            Held::Scalar(_) => None,
        }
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
