use std::collections::{BTreeSet, HashMap, HashSet};

use automerge::{AutoCommit, ChangeHash, ObjId};

use crate::copies::{Copies, Units};
use crate::model::{self, BLOCK, BLOCKS, VIEWS};
use crate::review_behind::{Mark, Marks, Theirs, marked};
use crate::review_links::linked_in;
use crate::review_moves::text_in;
use crate::review_stand::value_in;
use crate::review_work::Place;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{ActionId, CopiedRun, Document, Error};

pub(crate) type OnPages = HashMap<Document, HashMap<String, Theirs>>;
pub(crate) type WrittenOn = HashMap<Document, Vec<(String, ChangeHash)>>;

fn block_in(doc: &AutoCommit, path: &[String]) -> Option<String> {
    match path {
        [views, _] if views == VIEWS => {
            let held = value_in(doc, &[path, &[BLOCK.to_owned()]].concat(), None);
            held.and_then(|(held, _)| held.into_string().ok())
        }
        path => path.last().cloned(),
    }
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

pub(crate) fn is_live(doc: &AutoCommit, path: &[String]) -> bool {
    value_in(doc, path, None).is_some_and(|(_, entry)| !model::deleted(doc, &entry))
}

fn copied_on(document: &Document, copied: &[CopiedRun]) -> Copies {
    let mut copies = Copies::none();
    let copied = copied.iter().filter(|run| run.document == *document);
    copied.for_each(|run| copies.follow(run));
    copies
}

#[derive(Default)]
pub(crate) struct Tried {
    pub(crate) staying: HashSet<Place>,
    pub(crate) back: HashMap<Document, HashSet<ObjId>>,
    pub(crate) lost: HashMap<Document, BTreeSet<Mark>>,
}

impl<S: Store> Workspace<S> {
    pub(crate) fn staying(
        &mut self,
        together: &[ActionId],
        grown: Vec<(ActionId, Place)>,
        (theirs, written): (&OnPages, &WrittenOn),
        is_made: impl Fn(&Document, &str) -> bool,
    ) -> Result<Tried, Error> {
        let (mut ids, places): (Vec<ActionId>, Vec<Place>) = grown.into_iter().unzip();
        ids.dedup();
        let mut texts = Vec::new();
        for (document, path) in &places {
            let doc = self.doc(document)?;
            let block = block_in(doc, path).unwrap_or_default();
            let theirs = theirs.get(document).and_then(|known| known.get(&block));
            texts.push((text_in(doc, &block, None), block, theirs));
        }
        let mut linked: HashMap<&Document, HashMap<Mark, usize>> = HashMap::new();
        for (document, blocks) in written {
            let blocks: HashSet<&String> = blocks.iter().map(|(block, _)| block).collect();
            let doc = self.doc(document)?;
            let known = linked.entry(document).or_default();
            for block in blocks.into_iter().filter(|block| !is_made(document, block)) {
                linked_in(&text_in(doc, block, None), known);
            }
        }
        linked.retain(|_, known| !known.is_empty());
        let first = if written.is_empty() && ids.is_empty() {
            &[]
        } else {
            together
        };
        for tried in [first, &ids].into_iter().filter(|tried| !tried.is_empty()) {
            let tried = self.try_revert(tried, |workspace, taken| {
                let mut tried = Tried::default();
                for ((document, path), (was, block, theirs)) in places.iter().zip(&texts) {
                    let doc = workspace.doc(document)?;
                    if !is_live(doc, path) {
                        continue;
                    }
                    let left = text_in(doc, block, None);
                    let copies = copied_on(document, &taken.copied);
                    let (mut held, mut links) = (HashMap::new(), HashMap::new());
                    linked_in(&left, &mut held);
                    linked_in(was, &mut links);
                    if (links.iter()).all(|(mark, signs)| held.get(mark) >= Some(signs))
                        && theirs.is_none_or(|theirs| keeps(&left, &copies, theirs))
                    {
                        tried.staying.insert((document.clone(), path.clone()));
                    }
                }
                for (document, blocks) in written.iter().filter(|_| taken.left.texts > 0) {
                    let doc = workspace.doc(document)?;
                    let copies = copied_on(document, &taken.copied);
                    let back = tried.back.entry(document.clone()).or_default();
                    for (block, _) in blocks {
                        if is_live(doc, &[BLOCKS, block].map(str::to_owned)) {
                            let left = text_in(doc, block, None).items.into_iter();
                            back.extend(left.flat_map(|unit| copies.line(unit.id)));
                        }
                    }
                }
                for (document, was) in &linked {
                    let doc = workspace.doc(document)?;
                    let mut left = HashMap::new();
                    let blocks = written[*document].iter().map(|(block, _)| block);
                    for block in blocks.collect::<HashSet<_>>() {
                        linked_in(&text_in(doc, block, None), &mut left);
                    }
                    let lost = (was.iter()).filter(|(mark, signs)| left.get(mark) < Some(signs));
                    let lost: BTreeSet<Mark> = lost.map(|(mark, _)| mark.clone()).collect();
                    if !lost.is_empty() {
                        tried.lost.insert((*document).clone(), lost);
                    }
                }
                Ok(tried)
            });
            match tried {
                Err(Error::Conflict | Error::NoChange | Error::Purged) => {}
                tried => return tried,
            }
        }
        Ok(Tried::default())
    }
}
