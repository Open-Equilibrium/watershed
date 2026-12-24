use std::collections::{HashMap, HashSet};

use automerge::{AutoCommit, ObjId, ScalarValue};

use crate::copies::{Copies, Units};
use crate::model::{self, BLOCK, VIEWS};
use crate::review_behind::{Marks, Theirs, marked};
use crate::review_moves::text_in;
use crate::review_stand::value_in;
use crate::review_work::Place;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{ActionId, Document, Error};

pub(crate) type OnPages = HashMap<Document, HashMap<String, Theirs>>;

fn block_in(doc: &AutoCommit, path: &[String]) -> Option<String> {
    match path {
        [views, _] if views == VIEWS => {
            let held = value_in(doc, &[path, &[BLOCK.to_owned()]].concat(), None);
            held.and_then(|(held, _)| held.into_string().ok())
        }
        path => path.last().cloned(),
    }
}

fn linked_in(text: &Units) -> HashMap<(&str, &str), usize> {
    let mut linked = HashMap::new();
    for mark in &text.marks {
        if let ScalarValue::Str(value) = mark.value() {
            let known = linked.entry((mark.name(), value.as_str()));
            *known.or_default() += mark.end - mark.start;
        }
    }
    linked
}

fn keeps(left: &Units, copies: &Copies, theirs: &Theirs) -> bool {
    let marks = marked(left);
    let mut standing: HashMap<ObjId, Option<&Marks>> = HashMap::new();
    for unit in &left.items {
        let marks = marks.get(&unit.id);
        standing.extend(copies.line(unit.id.clone()).map(|id| (id, marks)));
    }
    theirs.iter().all(|(letter, marks)| {
        let left = standing.get(letter);
        left.is_some_and(|left| marks.is_empty() || left.is_some_and(|left| marks.is_subset(left)))
    })
}

impl<S: Store> Workspace<S> {
    pub(crate) fn staying(
        &mut self,
        together: &[ActionId],
        grown: Vec<(ActionId, Place)>,
        theirs: &OnPages,
    ) -> Result<HashSet<Place>, Error> {
        let (mut ids, places): (Vec<ActionId>, Vec<Place>) = grown.into_iter().unzip();
        ids.dedup();
        if ids.is_empty() {
            return Ok(HashSet::new());
        }
        let mut texts = Vec::new();
        for (document, path) in &places {
            let doc = self.doc(document)?;
            let block = block_in(doc, path).unwrap_or_default();
            let theirs = theirs.get(document).and_then(|known| known.get(&block));
            texts.push((text_in(doc, &block, None), block, theirs));
        }
        for tried in [together, &ids]
            .into_iter()
            .filter(|tried| !tried.is_empty())
        {
            let staying = self.try_revert(tried, |workspace, copied| {
                let mut staying = HashSet::new();
                for ((document, path), (was, block, theirs)) in places.iter().zip(&texts) {
                    let doc = workspace.doc(document)?;
                    let entry = value_in(doc, path, None);
                    if entry.is_none_or(|(_, entry)| model::deleted(doc, &entry)) {
                        continue;
                    }
                    let left = text_in(doc, block, None);
                    let mut copies = Copies::none();
                    let copied = copied.iter().filter(|run| run.document == *document);
                    copied.for_each(|run| copies.follow(run));
                    let linked = linked_in(&left);
                    let mut links = linked_in(was).into_iter();
                    if links.all(|(mark, signs)| linked.get(&mark) >= Some(&signs))
                        && theirs.is_none_or(|theirs| keeps(&left, &copies, theirs))
                    {
                        staying.insert((document.clone(), path.clone()));
                    }
                }
                Ok(staying)
            });
            match staying {
                Err(Error::Conflict | Error::NoChange | Error::Purged) => {}
                staying => return staying,
            }
        }
        Ok(HashSet::new())
    }
}
