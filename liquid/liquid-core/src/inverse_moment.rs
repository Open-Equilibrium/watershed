use std::cell::RefCell;
use std::collections::HashMap;

use automerge::{AutoCommit, ChangeHash, ObjId, ROOT, ReadDoc};

use crate::copies::{First, Heads, Held, first_fields};
use crate::inverse::Step;
use crate::inverse_sequence::Aligned;
use crate::inverse_shown::{Chosen, Stood};

const MANY: usize = 4;
const LARGER: usize = 16;

#[derive(Default)]
struct Known {
    asked: usize,
    whole: bool,
    fields: HashMap<String, Vec<Stood>>,
}

pub(crate) struct Moment<'a> {
    pub(crate) doc: &'a AutoCommit,
    pub(crate) heads: Heads<'a>,
    chosen: Option<&'a Chosen<'a>>,
    known: RefCell<HashMap<ObjId, Known>>,
}

impl<'a> Moment<'a> {
    pub(crate) fn of(doc: &'a AutoCommit, heads: Heads<'a>) -> Self {
        Self {
            doc,
            heads,
            chosen: None,
            known: RefCell::default(),
        }
    }

    pub(crate) fn before(
        doc: &'a AutoCommit,
        heads: &'a [ChangeHash],
        chosen: &'a Chosen<'a>,
    ) -> Self {
        Self {
            chosen: Some(chosen),
            ..Self::of(doc, Some(heads))
        }
    }

    pub(crate) fn held(&self, map: &ObjId, key: &str) -> Option<Held> {
        self.standing(map, key).pop().map(|(held, _)| held)
    }

    pub(crate) fn standing(&self, map: &ObjId, key: &str) -> Vec<Stood> {
        let mut known = self.known.borrow_mut();
        let known = known.entry(map.clone()).or_default();
        if let Some(found) = known.fields.get(key) {
            return found.clone();
        }
        known.asked += 1;
        if !known.whole && known.asked >= MANY && known.asked.is_power_of_two() {
            let most = known.asked * LARGER;
            self.learn(map, known, most);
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
            self.learn(map, known, usize::MAX);
        }
        let held = known.fields.iter().filter(|(_, stood)| !stood.is_empty());
        held.map(|(key, _)| key.clone()).collect()
    }

    fn learn(&self, map: &ObjId, known: &mut Known, most: usize) {
        let first = first_fields(self.doc, map, self.heads, most);
        known.whole = first.len() < most;
        for First { key, stood, single } in first {
            let stood = match single {
                true => vec![stood],
                false => self.read(map, &key),
            };
            known.fields.insert(key, stood);
        }
    }

    fn read(&self, map: &ObjId, key: &str) -> Vec<Stood> {
        let found = match self.heads {
            Some(heads) => self.doc.get_all_at(map, key, heads),
            None => self.doc.get_all(map, key),
        };
        let found = found.into_iter().flatten();
        let mut found: Vec<Stood> = found
            .map(|(value, id)| (Held::read(value, id.clone()), id))
            .collect();
        if let Some(chosen) = self.chosen
            && found.iter().any(|(_, id)| !chosen.made(id))
        {
            found.retain(|(_, id)| !chosen.made(id));
        }
        found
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
