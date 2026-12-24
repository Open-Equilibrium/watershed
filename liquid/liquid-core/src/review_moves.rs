use std::collections::{HashMap, HashSet};

use automerge::legacy::OpType;
use automerge::{AutoCommit, ChangeHash, ObjId, ObjType, ScalarValue, Value};

use crate::copies::{Copies, Heads, Held, Unit, Units};
use crate::model::{BLOCKS, DELETED, TEXT};
use crate::review_lines::thread_of;
use crate::review_stand::{Path, deletions, value_in};
use crate::review_work::is_work;
use crate::revision::batch_after;
use crate::revision_changes::{written_by, written_paths};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{ActionId, Actor, Document, Error, Operation};

pub(crate) struct Moved {
    pub(crate) into: String,
    from: String,
    units: Vec<(ObjId, ObjId)>,
}

struct Passage<'a> {
    units: Vec<&'a Unit>,
    text: String,
    is_line: bool,
}

fn char_of(unit: &Unit) -> Option<char> {
    match &unit.value {
        Held::Scalar(ScalarValue::Str(text)) => text.chars().next().filter(|sign| *sign != '\n'),
        _ => None,
    }
}

fn is_word(unit: Option<&Unit>) -> bool {
    unit.and_then(char_of).is_some_and(char::is_alphanumeric)
}

fn passage(line: &[Unit], (mut start, mut end): (usize, usize)) -> Option<Passage<'_>> {
    let before = |at: usize| at.checked_sub(1).and_then(|at| line.get(at));
    let is_split = |at: usize| is_word(before(at)) && is_word(line.get(at));
    while start < end && is_split(start) {
        start += 1;
    }
    while start < end && is_split(end) {
        end -= 1;
    }
    let is_blank = |at: usize| char_of(&line[at]).is_none_or(char::is_whitespace);
    while start < end && is_blank(start) {
        start += 1;
    }
    while start < end && is_blank(end - 1) {
        end -= 1;
    }
    let units: Vec<&Unit> = line[start..end].iter().collect();
    let text: String = units.iter().filter_map(|unit| char_of(unit)).collect();
    let mut around = (0..start).chain(end..line.len());
    let is_line = around.all(is_blank);
    (!units.is_empty()).then_some(Passage {
        units,
        text,
        is_line,
    })
}

fn passages<'a>(units: &'a [Unit], known: &[Unit]) -> Vec<Passage<'a>> {
    let known: HashSet<&ObjId> = known.iter().map(|unit| &unit.id).collect();
    let mut found = Vec::new();
    for line in units.split(|unit| char_of(unit).is_none()) {
        let mut at = 0;
        while at < line.len() {
            let is_new = |unit: &&Unit| !known.contains(&unit.id);
            let end = at + line[at..].iter().take_while(is_new).count();
            found.extend(passage(line, (at, end)));
            at = end + 1;
        }
    }
    found
}

fn place_in(text: &str, part: &str) -> Option<usize> {
    let ends = |text: &str| text.chars().next_back().is_some_and(char::is_alphanumeric);
    let begins = |text: &str| text.starts_with(char::is_alphanumeric);
    let mut found = text.match_indices(part).map(|(at, _)| at);
    let at = found.find(|at| {
        let (before, after) = (&text[..*at], &text[at + part.len()..]);
        !(ends(before) && begins(part) || ends(part) && begins(after))
    });
    at.map(|at| text[..at].chars().count())
}

fn shared(put: &Passage, cut: &Passage) -> Option<Vec<(ObjId, ObjId)>> {
    let is_cut_whole = put.text.len() >= cut.text.len();
    let (more, less) = if is_cut_whole { (put, cut) } else { (cut, put) };
    let at = place_in(&more.text, &less.text)?;
    let is_told = more.text == less.text
        || is_cut_whole && cut.is_line
        || less.text.split_whitespace().nth(1).is_some();
    let first = if is_cut_whole { (at, 0) } else { (0, at) };
    let units = put.units[first.0..].iter().zip(&cut.units[first.1..]);
    let units = units.map(|(put, cut)| (put.id.clone(), cut.id.clone()));
    is_told.then(|| units.take(less.units.len()).collect())
}

fn text_in(doc: &AutoCommit, block: &str, heads: Heads) -> Units {
    let entry = [BLOCKS, block].map(str::to_owned);
    if !deletions(doc, &entry, heads).is_empty() {
        return Units::default();
    }
    let path = [BLOCKS, block, TEXT].map(str::to_owned);
    match value_in(doc, &path, heads) {
        Some((Value::Object(ObjType::Text), text)) => {
            Units::read(doc, &text, heads).unwrap_or_default()
        }
        _ => Units::default(),
    }
}

pub(crate) fn blocks_written(paths: &[Path]) -> HashSet<&str> {
    let blocks = paths.iter().filter_map(|path| match path.as_slice() {
        [blocks, block, ..] if blocks == BLOCKS => Some(block.as_str()),
        _ => None,
    });
    blocks.collect()
}

pub(crate) fn moves_of(doc: &mut AutoCommit, hash: &ChangeHash) -> Vec<Moved> {
    let mut put: HashSet<String> = HashSet::new();
    let mut cut: HashSet<String> = HashSet::new();
    written_by(doc, hash, |map, key, action| match (map, key, action) {
        ([blocks, block, text], None, OpType::Put(ScalarValue::Str(_)))
            if blocks == BLOCKS && text == TEXT =>
        {
            put.insert(block.clone());
        }
        ([blocks, block, text], None, OpType::Delete) if blocks == BLOCKS && text == TEXT => {
            cut.insert(block.clone());
        }
        ([blocks, block], Some(DELETED), OpType::Put(ScalarValue::Boolean(true)))
            if blocks == BLOCKS =>
        {
            cut.insert(block.clone());
        }
        _ => {}
    });
    if put.is_empty() || !cut.iter().any(|from| put.iter().any(|into| into != from)) {
        return Vec::new();
    }
    let before = doc.get_change_meta_by_hash(hash);
    let before = before.map_or_else(Vec::new, |change| change.deps.to_vec());
    let after = [*hash];
    let read = |block: &String| {
        let then = text_in(doc, block, Some(&before));
        (block.clone(), then, text_in(doc, block, Some(&after)))
    };
    let (put, cut): (Vec<_>, Vec<_>) = (
        put.iter().map(read).collect(),
        cut.iter().map(read).collect(),
    );
    let mut moves = Vec::new();
    for (from, then, now) in &cut {
        let lost = passages(&then.items, &now.items);
        let stays: Vec<String> = now
            .items
            .split(|unit| char_of(unit).is_none())
            .map(|line| line.iter().filter_map(char_of).collect())
            .collect();
        for (into, then, now) in put.iter().filter(|(into, ..)| into != from) {
            let typed = passages(&now.items, &then.items);
            let pairs = typed
                .iter()
                .flat_map(|put| lost.iter().map(move |cut| (put, cut)));
            let units: Vec<_> = pairs
                .filter(|(put, cut)| {
                    let less = if put.text.len() < cut.text.len() {
                        put
                    } else {
                        cut
                    };
                    !stays.iter().any(|line| line.contains(&less.text))
                })
                .filter_map(|(put, cut)| shared(put, cut))
                .flatten()
                .collect();
            if !units.is_empty() {
                moves.push(Moved {
                    into: into.clone(),
                    from: from.clone(),
                    units,
                });
            }
        }
    }
    moves
}

fn has_own_value(value: &ScalarValue) -> bool {
    matches!(value, ScalarValue::Str(_))
}

fn marked(units: &Units) -> HashSet<(&ObjId, &str, String)> {
    let marks = units
        .marks
        .iter()
        .filter(|mark| has_own_value(mark.value()));
    let marked = marks.flat_map(|mark| {
        let first = units.items.partition_point(|unit| unit.start < mark.start);
        let inside = units.items[first..].iter();
        let inside = inside.take_while(|unit| unit.start < mark.end);
        inside.map(|unit| (&unit.id, mark.name(), mark.value().to_string()))
    });
    marked.collect()
}

struct Behind {
    of: HashMap<ObjId, String>,
    is_marked: bool,
}

impl Behind {
    fn made(&self, change: &automerge::Change) -> Vec<ObjId> {
        let made = change.start_op().get()..=change.max_op();
        let ids = self.of.keys().filter(|id| {
            matches!(id, ObjId::Id(counter, by, _) if by == change.actor_id() && made.contains(counter))
        });
        ids.cloned().collect()
    }

    fn is_shaped(&self, doc: &mut AutoCommit, change: &automerge::Change) -> bool {
        let held: HashSet<&String> = self.of.values().collect();
        let paths = written_paths(doc, &change.hash());
        let (after, before) = ([change.hash()], change.deps());
        paths.iter().any(|path| match path.as_slice() {
            [blocks, block, text] if blocks == BLOCKS && text == TEXT => {
                let is_held = self.is_marked && held.contains(block);
                is_held && {
                    let now = text_in(doc, block, Some(&after));
                    let then = text_in(doc, block, Some(before));
                    let then = marked(&then);
                    let mut new = marked(&now).into_iter().filter(|mark| !then.contains(mark));
                    new.any(|(id, ..)| self.of.contains_key(id))
                }
            }
            [blocks, block, .., last] if path.len() > 2 => {
                blocks == BLOCKS
                    && last != DELETED
                    && held.contains(block)
                    && is_work(path, &path[..2])
            }
            _ => false,
        })
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn person_behind(
        &mut self,
        page: &Document,
        at: &ActionId,
        moved: Moved,
        copies: &Copies,
    ) -> Result<Option<(ActionId, Actor)>, Error> {
        let now = text_in(self.doc(page)?, &moved.into, None);
        let stands: HashSet<ObjId> = now
            .items
            .iter()
            .flat_map(|unit| copies.line(unit.id.clone()))
            .collect();
        let put: HashSet<&ObjId> = moved.units.iter().map(|(put, _)| put).collect();
        let mut marks = marked(&now).into_iter();
        let is_marked =
            marks.any(|(id, ..)| copies.line(id.clone()).any(|older| put.contains(&older)));
        let units = moved.units.into_iter();
        let units = units.filter(|(put, _)| stands.contains(put));
        let mut behind = Behind {
            of: units.map(|(_, cut)| (cut, moved.from.clone())).collect(),
            is_marked,
        };
        let mut before = at.clone();
        let mut count = 0;
        while !behind.of.is_empty() {
            let limit = batch_after(count);
            let actions =
                self.store
                    .history_of(std::slice::from_ref(page), Some(&before), limit)?;
            let Some(last) = actions.last() else {
                break;
            };
            before = last.id.clone();
            count += actions.len();
            for action in actions {
                let by = action.approver.unwrap_or(action.actor);
                let is_agent = matches!(thread_of(&by), Actor::Agent { .. });
                let mut copies = Copies::none();
                let is_revert = match &action.operation {
                    Operation::Revert { copied, .. } | Operation::Restore { copied, .. } => {
                        copied
                            .iter()
                            .filter(|run| run.document == *page)
                            .for_each(|run| {
                                copies.follow(run);
                            });
                        true
                    }
                    _ => false,
                };
                for (_, hash) in action.changes.iter().filter(|(known, _)| known == page) {
                    let doc = self.doc(page)?;
                    let Some(change) = doc.get_change_by_hash(hash) else {
                        continue;
                    };
                    let made = behind.made(&change);
                    if !is_agent && !is_revert {
                        if !made.is_empty() || behind.is_shaped(doc, &change) {
                            return Ok(Some((action.id, by)));
                        }
                        continue;
                    }
                    if made.is_empty() {
                        continue;
                    }
                    if is_revert {
                        for id in made {
                            let older = copies.line(id.clone()).last();
                            if let Some(block) = behind.of.remove(&id)
                                && let Some(older) = older.filter(|older| *older != id)
                            {
                                behind.of.insert(older, block);
                            }
                        }
                        continue;
                    }
                    let moves = moves_of(doc, hash).into_iter();
                    let moves: Vec<(ObjId, (ObjId, String))> = moves
                        .flat_map(|moved| {
                            let from = moved.from;
                            let units = moved.units.into_iter();
                            units.map(move |(put, cut)| (put, (cut, from.clone())))
                        })
                        .collect();
                    let made: HashSet<ObjId> = made.into_iter().collect();
                    behind.of.retain(|id, _| !made.contains(id));
                    let moves = moves.into_iter().filter(|(put, _)| made.contains(put));
                    behind.of.extend(moves.map(|(_, cut)| cut));
                }
            }
        }
        Ok(None)
    }
}
