use std::collections::{BTreeSet, HashMap, HashSet};

use automerge::legacy::OpType;
use automerge::{AutoCommit, ChangeHash, ObjId, ScalarValue};

use crate::copies::Units;
use crate::model::BLOCKS;
use crate::review_behind::{Mark, Writer, Writers, marked};
use crate::review_moves::text_in;
use crate::revision_changes::written_by;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{ActionId, Actor, Document, Error};

pub(crate) type LinkedBy = HashMap<ChangeHash, Vec<(ActionId, Actor)>>;

struct Linked {
    letter: ObjId,
    mark: Mark,
    put: ChangeHash,
}

pub(crate) fn linked_in(text: &Units, linked: &mut HashMap<Mark, usize>) {
    for mark in &text.marks {
        if let ScalarValue::Str(value) = mark.value() {
            let known = linked.entry((mark.name().to_owned(), value.to_string()));
            *known.or_default() += mark.end - mark.start;
        }
    }
}

fn marked_with(doc: &mut AutoCommit, hash: &ChangeHash, lost: &BTreeSet<Mark>) -> HashSet<String> {
    let mut found = HashSet::new();
    written_by(doc, hash, |map, _, action| {
        if let ([blocks, block, ..], OpType::MarkBegin(mark)) = (map, action)
            && blocks == BLOCKS
            && let ScalarValue::Str(value) = &mark.value
            && lost.contains(&(mark.name.to_string(), value.to_string()))
        {
            found.insert(block.clone());
        }
    });
    found
}

impl<S: Store> Workspace<S> {
    pub(crate) fn linked_by(
        &mut self,
        page: &Document,
        written: &[(String, ChangeHash)],
        lost: &BTreeSet<Mark>,
    ) -> Result<LinkedBy, Error> {
        let doc = self.doc(page)?;
        let mut open: Vec<Linked> = Vec::new();
        let mut seen = HashSet::new();
        for (block, hash) in written.iter().rev() {
            if !seen.insert(block) {
                continue;
            }
            for (letter, marks) in marked(&text_in(doc, block, None)) {
                let made = doc.hash_for_opid(letter);
                let made = made.filter(|made| written.contains(&(block.clone(), *made)));
                let marks = marks.intersection(lost).cloned();
                open.extend(marks.map(|mark| Linked {
                    letter: letter.clone(),
                    mark,
                    put: made.unwrap_or(*hash),
                }));
            }
        }
        let changes = doc.get_changes_meta(&[]).into_iter().rev();
        let changes: Vec<(ChangeHash, Vec<ChangeHash>)> = changes
            .map(|change| (change.hash, change.deps.to_vec()))
            .collect();
        let mut writers = Writers::on(page);
        let mut found = LinkedBy::new();
        for (hash, before) in changes {
            if open.is_empty() {
                break;
            }
            for block in marked_with(self.doc(page)?, &hash, lost) {
                let doc = self.doc(page)?;
                let (then, now) = (
                    text_in(doc, &block, Some(&before)),
                    text_in(doc, &block, Some(&[hash])),
                );
                let (then, now) = (marked(&then), marked(&now));
                let set = |linked: &mut Linked| {
                    let holds = |marks: &HashMap<&ObjId, crate::review_behind::Marks>| {
                        let marks = marks.get(&linked.letter);
                        marks.is_some_and(|marks| marks.contains(&linked.mark))
                    };
                    holds(&now) && !holds(&then)
                };
                let set: Vec<Linked> = open.extract_if(.., set).collect();
                if set.is_empty() {
                    continue;
                }
                let Some(writer) = writers.of(&mut self.store, &hash)? else {
                    continue;
                };
                for linked in set {
                    match &writer.2 {
                        Writer::Agent => {}
                        Writer::Person => {
                            let by = (writer.0.clone(), writer.1.clone());
                            let known: &mut Vec<_> = found.entry(linked.put).or_default();
                            if !known.contains(&by) {
                                known.push(by);
                            }
                        }
                        Writer::Copy(copies) => {
                            let letter = copies.line(linked.letter.clone()).last();
                            let letter = letter.filter(|letter| *letter != linked.letter);
                            open.extend(letter.map(|letter| Linked { letter, ..linked }));
                        }
                    }
                }
            }
        }
        Ok(found)
    }
}
