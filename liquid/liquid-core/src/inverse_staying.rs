use std::collections::{BTreeMap, BTreeSet, HashMap};

use automerge::{ActorId, AutoCommit, Change, ChangeHash, ObjId, ROOT};

use crate::calculation::LINES;
use crate::copies::{Copies, Heads, Held, Made, Units, Was, alike, fields, was};
use crate::drawing::ELEMENTS;
use crate::inverse::{Settled, Step, align, by_key, held, touched};
use crate::inverse_sequence::{Aligned, Rewrite};
use crate::model::{self, BLOCK, BLOCKS, TEXT, VIEWS};
use crate::tab::TABS;
use crate::{Document, Error};

pub(crate) const LISTS: [&str; 3] = [LINES, ELEMENTS, TABS];

#[derive(Default)]
pub(crate) struct Others(HashMap<ActorId, BTreeMap<u64, u64>>);

impl Others {
    pub(crate) fn of(doc: &mut AutoCommit, changes: &[ChangeHash]) -> Self {
        let mut others = Self::default();
        for hash in changes {
            if let Some(change) = doc.get_change_by_hash(hash) {
                let made = others.0.entry(change.actor_id().clone()).or_default();
                made.insert(change.start_op().get(), change.max_op());
            }
        }
        others
    }

    fn added(&self, copies: &Copies, id: &ObjId) -> bool {
        let ObjId::Id(counter, by, _) = copies.origin(id) else {
            return false;
        };
        let made = self.0.get(&by);
        let made = made.and_then(|made| made.range(..=counter).next_back());
        made.is_some_and(|(_, last)| counter <= *last)
    }
}

type Entry = (String, String);

#[derive(Default)]
pub(crate) struct Staying {
    entries: BTreeSet<Entry>,
    pub(crate) maps: Vec<(ObjId, String, Option<Held>)>,
    pub(crate) sequences: Vec<(ObjId, Rewrite)>,
}

pub(crate) fn shown(doc: &AutoCommit, (map, id): (&str, &str), heads: Heads) -> Option<ObjId> {
    let entry = by_key(doc, &by_key(doc, &ROOT, map, heads)?, id, heads)?;
    let deleted = held(doc, &entry, model::DELETED, heads);
    (deleted == Some(Held::Scalar(false.into()))).then_some(entry)
}

pub(crate) fn listed(doc: &AutoCommit, list: &ObjId, heads: Heads) -> Vec<(String, ObjId)> {
    let entries = fields(doc, list, heads).into_iter();
    let entries = entries.filter_map(|(key, held)| match held {
        Held::Object(_, id) => Some((key, id)),
        Held::Scalar(_) => None,
    });
    entries
        .filter(|(_, entry)| {
            held(doc, entry, model::DELETED, heads) == Some(Held::Scalar(false.into()))
        })
        .collect()
}

impl Staying {
    pub(crate) fn of(
        doc: &AutoCommit,
        document: &Document,
        touched: &BTreeSet<Entry>,
        (before, after): (&[ChangeHash], &[ChangeHash]),
        (others, copies): (&Others, &Copies),
    ) -> Settled<Self> {
        let mut staying = Self::default();
        if others.0.is_empty() || !matches!(document, Document::Page(_)) {
            return Ok(Ok(staying));
        }
        let came: BTreeSet<&Entry> = touched
            .iter()
            .filter(|(map, id)| {
                if ![BLOCKS, VIEWS].contains(&map.as_str()) {
                    return false;
                }
                let at = |heads| shown(doc, (map, id), heads);
                at(Some(before)).is_none() && at(Some(after)).is_some() && at(None).is_some()
            })
            .collect();
        for (map, id) in came.iter().filter(|(map, _)| map == VIEWS) {
            let Some(view) = shown(doc, (map, id), None) else {
                continue;
            };
            let block = model::string(doc, &view, BLOCK).unwrap_or_default();
            let within = shown(doc, (BLOCKS, &block), None);
            let holds = [Some(view), within].into_iter().flatten();
            let mut added = false;
            for entry in holds {
                added = added || holds_added(doc, &entry, others, copies)?;
            }
            if added {
                staying.entries.insert((map.clone(), id.clone()));
                let block = (BLOCKS.to_owned(), block);
                staying.entries.extend(came.get(&block).copied().cloned());
            }
        }
        let entries = staying.entries.clone();
        for (map, id) in &entries {
            let at = |heads| shown(doc, (map, id), heads);
            let (Some(made), Some(here)) = (at(Some(after)), at(None)) else {
                continue;
            };
            if let Err(open) = staying.strip(doc, (&made, after), &here, copies)? {
                return Ok(Err(open));
            }
        }
        Ok(Ok(staying))
    }

    pub(crate) fn blocks(&self) -> usize {
        let views = self.entries.iter().filter(|(map, _)| map == VIEWS);
        views.count()
    }

    pub(crate) fn holds(&self, map: &str, id: &str) -> bool {
        self.entries
            .iter()
            .any(|held| held.0 == map && held.1 == id)
    }

    pub(crate) fn paths(&self) -> BTreeSet<Vec<String>> {
        let entries = self.entries.iter();
        entries
            .map(|(map, id)| vec![map.clone(), id.clone()])
            .collect()
    }

    fn strip(
        &mut self,
        doc: &AutoCommit,
        (made, after): (&ObjId, &[ChangeHash]),
        here: &ObjId,
        copies: &Copies,
    ) -> Settled<()> {
        for list in LISTS {
            let (Some(made), Some(here)) = (
                by_key(doc, made, list, Some(after)),
                by_key(doc, here, list, None),
            ) else {
                continue;
            };
            for (id, _) in listed(doc, &made, Some(after)) {
                let was = held(doc, &made, &id, Some(after));
                let now = held(doc, &here, &id, None);
                if alike(doc, (was.as_ref(), Some(after)), (now.as_ref(), None))? {
                    self.maps.push((here.clone(), id, None));
                }
            }
        }
        if let (Some(made), Some(here)) = (
            by_key(doc, made, TEXT, Some(after)),
            by_key(doc, here, TEXT, None),
        ) {
            match without(doc, (&made, after), &here, copies)? {
                Ok(rewrite) => self.sequences.push((here, rewrite)),
                Err(open) => return Ok(Err(open)),
            }
        }
        Ok(Ok(()))
    }
}

fn holds_added(
    doc: &AutoCommit,
    entry: &ObjId,
    others: &Others,
    copies: &Copies,
) -> Result<bool, Error> {
    for list in LISTS {
        if let Some(list) = by_key(doc, entry, list, None) {
            let mut entries = listed(doc, &list, None).into_iter();
            if entries.any(|(_, id)| others.added(copies, &id)) {
                return Ok(true);
            }
        }
    }
    let Some(text) = by_key(doc, entry, TEXT, None) else {
        return Ok(false);
    };
    let units = Units::read(doc, &text, None)?.items.into_iter();
    let mut units = units.filter(|unit| !unit.value.opens());
    Ok(units.any(|unit| others.added(copies, &unit.id)))
}

fn without(
    doc: &AutoCommit,
    (made, after): (&ObjId, &[ChangeHash]),
    here: &ObjId,
    copies: &Copies,
) -> Settled<Rewrite> {
    let read = || Units::read(doc, made, Some(after));
    let (made, now) = (read()?, Units::read(doc, here, None)?);
    let (found, open) = was(doc, (&[], &made.items), &[], &now.items, copies);
    if let Some(open) = open {
        return Ok(Err(open));
    }
    let mut openings: Vec<usize> = Vec::new();
    let mut opening = None;
    for (unit, was) in now.items.iter().zip(&found) {
        if unit.value.opens() {
            opening = was.after;
        } else if *was == Was::NOTHING {
            openings.extend(opening.take());
        }
    }
    openings.sort_unstable();
    let mut kept = read()?;
    kept.marks.clear();
    let mut place = 0;
    kept.items.retain(|_| {
        place += 1;
        openings.binary_search(&(place - 1)).is_ok()
    });
    let mut aligned = Aligned::new(
        doc,
        (kept, made),
        (openings.into_iter().map(Some).collect(), None),
        (Some(here.clone()), now),
        copies,
    );
    match aligned.open.take() {
        Some(open) => Ok(Err(open)),
        None => Ok(Ok(aligned.rewrite().0)),
    }
}

fn hidden_by(doc: &AutoCommit, change: &Change) -> Vec<Entry> {
    let touched = touched(doc, std::slice::from_ref(change)).into_values();
    let touched = touched.filter(|found| found.keys.contains(model::DELETED));
    let entries = touched.filter_map(|found| match &found.path[..] {
        [Step::Key(map), Step::Key(id)] => Some((map.clone(), id.clone())),
        _ => None,
    });
    let hidden = |(map, id): &Entry| {
        let at = |heads| shown(doc, (map, id), Some(heads));
        at(change.deps()).is_some() && at(&[change.hash()]).is_none()
    };
    entries.filter(hidden).collect()
}

pub(crate) fn cut_again(
    doc: &mut AutoCommit,
    changes: &[Change],
    again: &Change,
    copies: &Copies,
) -> Settled<Made> {
    let (before, after) = (again.deps(), &[again.hash()][..]);
    let hidden = changes.iter().flat_map(|change| hidden_by(doc, change));
    let hidden: BTreeSet<Entry> = hidden.collect();
    let (mut lines, mut texts) = (Vec::new(), Vec::new());
    for (map, id) in &hidden {
        let at = |heads| shown(doc, (map, id), heads);
        let (Some(was), Some(made), Some(here)) = (at(Some(before)), at(Some(after)), at(None))
        else {
            continue;
        };
        for list in LISTS {
            let (Some(was), Some(made), Some(here)) = (
                by_key(doc, &was, list, Some(before)),
                by_key(doc, &made, list, Some(after)),
                by_key(doc, &here, list, None),
            ) else {
                continue;
            };
            let stay = listed(doc, &made, Some(after));
            for (id, _) in listed(doc, &was, Some(before)) {
                let cut = stay.iter().all(|(stays, _)| *stays != id);
                let entry = by_key(doc, &here, &id, None).filter(|_| cut);
                lines.extend(entry.filter(|entry| model::is_undone(doc, entry)));
            }
        }
        let Some(text) = by_key(doc, &was, TEXT, Some(before)) else {
            continue;
        };
        let path = [map, id, TEXT].map(|key| Step::Key(key.to_owned()));
        let mut aligned = align(doc, &path, &text, (before, after), copies)?;
        if let Some(open) = aligned.open.take() {
            return Ok(Err(open));
        }
        if let Some(here) = aligned.here.clone() {
            texts.push((here, aligned.rewrite().0));
        }
    }
    let mut made = Made::default();
    for line in &lines {
        model::revive(doc, line)?;
    }
    for (text, rewrite) in texts {
        rewrite.write(doc, &text, before, &mut made)?;
    }
    Ok(Ok(made))
}
