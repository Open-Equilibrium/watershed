use std::cell::RefCell;
use std::collections::HashMap;

use automerge::{AutoCommit, ChangeHash, ObjId, ROOT, ReadDoc};

use crate::copies::{Heads, Held};
use crate::inverse::{Step, by_key, held};
use crate::inverse_sequence::Aligned;
use crate::inverse_shown::{Chosen, Stood, held_as};

type Maps = HashMap<String, Option<ObjId>>;

pub(crate) struct Moment<'a> {
    pub(crate) doc: &'a AutoCommit,
    pub(crate) heads: Heads<'a>,
    chosen: Option<&'a Chosen<'a>>,
    known: RefCell<HashMap<ObjId, Maps>>,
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
        match self.chosen {
            Some(_) => self.standing(map, key).pop().map(|(held, _)| held),
            None => held(self.doc, map, key, self.heads),
        }
    }

    pub(crate) fn standing(&self, map: &ObjId, key: &str) -> Vec<Stood> {
        let found = match self.heads {
            Some(heads) => self.doc.get_all_at(map, key, heads),
            None => self.doc.get_all(map, key),
        };
        let found = found.into_iter().flatten();
        let mut found: Vec<Stood> = found
            .map(|(value, id)| (held_as(value, id.clone()), id))
            .collect();
        if let Some(chosen) = self.chosen
            && found.iter().any(|(_, id)| !chosen.made(id))
        {
            found.retain(|(_, id)| !chosen.made(id));
        }
        found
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
