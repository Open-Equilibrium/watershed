use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::Transactable;
use automerge::{AutoCommit, Change, ChangeHash, ObjId, Prop, ROOT, ReadDoc, ScalarValue};

use crate::calculation::LINES;
use crate::copies::{Copies, Heads, Held, Made, Open, Units, alike, fields, pair_copies, places};
use crate::inverse_sequence::{Aligned, Rewrite, put};
use crate::inverse_staying::{Others, Staying};
use crate::patch::{self, object};
use crate::source::SOURCES;
use crate::{
    BlockId, CopiedRun, Document, Error, FieldId, connection, database, link_index, model,
    numbering, row_move, section_value, values,
};
use crate::{app_draft, entry_map, root_map};

const MARK: &str = "ai.";

pub(crate) type Settled<T> = Result<Result<T, Open>, Error>;

pub(crate) type Gone = HashSet<(&'static str, String)>;

fn stays(document: &Document, gone: &Gone, path: &[Step], key: &str) -> bool {
    let keys: Vec<&str> = path
        .iter()
        .map_while(|step| match step {
            Step::Key(key) => Some(key.as_str()),
            Step::Item(..) => None,
        })
        .collect();
    let top = keys.first().copied().unwrap_or(key);
    if patch::is_mark_key(key)
        || connection::is_link(document, &keys, key)
        || *document == Document::Workspace
            && [section_value::REGISTRY, link_index::LINKS].contains(&top)
    {
        return true;
    }
    if *document == Document::Workspace && numbering::is_carried(key) {
        return true;
    }
    if let Document::Table(_) = document {
        let row = match &keys[..] {
            [_, _, map, row, ..] if *map == database::ROWS => Some((*row).to_owned()),
            [_, _, map] if *map == database::ROWS => Some(key.to_owned()),
            [_, _] => row_move::moved_row(key).map(|row| row.to_string()),
            _ => None,
        };
        return row.is_some_and(|row| gone.contains(&(database::ROWS, row)));
    }
    let entry = keys.get(1).copied().unwrap_or(key);
    let returns = top == SOURCES && key == model::DELETED;
    let lost = |(map, id): &(&str, String)| *map == top && id == entry;
    !keys.is_empty() && !returns && gone.iter().any(lost)
}

#[derive(Clone, PartialEq)]
enum Step {
    Key(String),
    Item(ObjId, ObjId),
}

#[derive(Default)]
struct Touched {
    path: Vec<Step>,
    made: bool,
    items: bool,
    keys: BTreeSet<String>,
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

pub(crate) fn by_key(doc: &AutoCommit, map: &ObjId, key: &str, heads: Heads) -> Option<ObjId> {
    match held(doc, map, key, heads)? {
        Held::Object(_, id) => Some(id),
        Held::Scalar(_) => None,
    }
}

fn by_keys(doc: &AutoCommit, path: &[Step], heads: Heads) -> Option<ObjId> {
    path.iter().try_fold(ROOT, |map, step| match step {
        Step::Key(key) => by_key(doc, &map, key, heads),
        Step::Item(..) => None,
    })
}

fn align(
    doc: &AutoCommit,
    path: &[Step],
    sequence: &ObjId,
    (before, after): (&[ChangeHash], &[ChangeHash]),
    copies: &Copies,
) -> Result<Aligned, Error> {
    let then = |heads: &[ChangeHash]| {
        if by_keys(doc, path, Some(heads)).as_ref() == Some(sequence) {
            Units::read(doc, sequence, Some(heads))
        } else {
            Ok(Units::default())
        }
    };
    let found = by_keys(doc, path, None);
    let same = found.as_ref().map(|here| copies.same(doc, here, sequence));
    let (same, open) = match same.transpose() {
        Ok(same) => (same == Some(true), None),
        Err(open) => (false, Some(open)),
    };
    let here = found.filter(|_| same);
    let now = match &here {
        Some(here) => Units::read(doc, here, None)?,
        None => Units::default(),
    };
    let (was, made) = (then(before)?, then(after)?);
    let mut kept = places(&was.items, &made.items);
    let unpaired = pair_copies(
        doc,
        (&was.items, before),
        (&made.items, after),
        &mut kept,
        copies,
    )?;
    Ok(Aligned::new(
        doc,
        (was, made),
        (kept, open.or(unpaired)),
        (here, now),
        copies,
    ))
}

fn touched(doc: &AutoCommit, changes: &[Change]) -> BTreeMap<ObjId, Touched> {
    let mut all: BTreeMap<ObjId, Touched> = BTreeMap::new();
    for change in changes {
        for (id, operation) in (change.start_op().get()..).zip(change.decode().operations) {
            let container = object(&operation.obj);
            let entry = all
                .entry(container.clone())
                .or_insert_with_key(|container| {
                    let mut child = container.clone();
                    let mut path = Vec::new();
                    let parents = doc.parents_at(container, change.deps());
                    for parent in parents.into_iter().flatten() {
                        path.push(match parent.prop {
                            Prop::Map(key) => Step::Key(key),
                            Prop::Seq(_) => Step::Item(parent.obj.clone(), child),
                        });
                        child = parent.obj;
                    }
                    path.reverse();
                    Touched {
                        path,
                        ..Touched::default()
                    }
                });
            let made = ObjId::Id(id, change.actor_id().clone(), 0);
            let step = match operation.key {
                Key::Map(key) => {
                    entry.keys.insert(key.to_string());
                    Step::Key(key.to_string())
                }
                Key::Seq(_) => {
                    entry.items = true;
                    Step::Item(container, made.clone())
                }
            };
            if matches!(operation.action, OpType::Make(_)) {
                let mut path = entry.path.clone();
                path.push(step);
                let made = all.entry(object(&ObjectId::Id(OpId(id, change.actor_id().clone()))));
                made.or_default().path = path;
            }
        }
    }
    let ranges: Vec<_> = changes
        .iter()
        .map(|change| (change.actor_id(), change.start_op().get()..=change.max_op()))
        .collect();
    for (id, touched) in &mut all {
        touched.made = matches!(id, ObjId::Id(counter, actor, _) if ranges
            .iter()
            .any(|(by, made)| *by == actor && made.contains(counter)));
    }
    all
}

fn entries_in(touched: &BTreeMap<ObjId, Touched>) -> BTreeSet<(String, String)> {
    let mut entries = BTreeSet::new();
    for found in touched.values() {
        let mut path = entry_of(&found.path).into_iter();
        match (path.next(), path.next()) {
            (Some(map), Some(id)) => {
                entries.insert((map, id));
            }
            (Some(map), None) => {
                entries.extend(found.keys.iter().map(|id| (map.clone(), id.clone())));
            }
            _ => {}
        }
    }
    entries
}

fn runs(changes: &[Change]) -> Vec<&[Change]> {
    let mut runs = Vec::new();
    let mut first = 0;
    let mut hashes: HashSet<ChangeHash> = HashSet::new();
    for (at, change) in changes.iter().enumerate() {
        let known = |dep| hashes.contains(dep) || changes[first].deps().contains(dep);
        if at > first && !change.deps().iter().all(known) {
            runs.push(&changes[first..at]);
            first = at;
            hashes.clear();
        }
        hashes.insert(change.hash());
    }
    if first < changes.len() {
        runs.push(&changes[first..]);
    }
    runs
}

fn begins(run: &[Change]) -> bool {
    run[0].deps().iter().all(root_map::is_fixed)
}

#[derive(Default)]
pub(crate) struct Taken {
    pub(crate) copied: Vec<CopiedRun>,
    pub(crate) changed: bool,
    pub(crate) left: crate::Left,
}

impl Taken {
    pub(crate) fn unwritten(&self) -> Error {
        if self.left != crate::Left::default() {
            Error::Conflict
        } else {
            Error::NoChange
        }
    }
}

pub(crate) fn take_back(
    doc: &mut AutoCommit,
    (document, gone): (&Document, &Gone),
    changes: &[Change],
    (others, copies): (&Others, &Copies),
) -> Settled<Taken> {
    let start = doc.get_heads();
    let mut taken = Taken::default();
    let mut left = Left::new();
    let mut entries: BTreeSet<Vec<String>> = BTreeSet::new();
    let runs = runs(changes);
    for run in runs.iter().rev().filter(|run| !begins(run)) {
        let heads = (run[0].deps().to_vec(), vec![run[run.len() - 1].hash()]);
        let inverse = if taken.copied.is_empty() {
            Inverse::of(
                doc,
                (document, gone),
                run,
                heads,
                (others, copies),
                &mut left,
            )?
        } else {
            let mut copies = copies.clone();
            taken.copied.iter().for_each(|run| copies.follow_newer(run));
            Inverse::of(
                doc,
                (document, gone),
                run,
                heads,
                (others, &copies),
                &mut left,
            )?
        };
        let inverse = match inverse {
            Ok(inverse) => inverse,
            Err(open) => return Ok(Err(open)),
        };
        entries.extend(inverse.entries.iter().cloned());
        taken.left.texts += inverse.texts;
        taken.left.blocks += inverse.blocks;
        taken
            .copied
            .extend(inverse.write(doc, gone)?.noted(document));
    }
    taken.changed = runs.len() == 1 && doc.pending_ops() > 0;
    for entry in entries.iter().filter(|_| runs.len() > 1) {
        let (was, now) = (
            entry_at(doc, entry, Some(&start)),
            entry_at(doc, entry, None),
        );
        taken.changed =
            taken.changed || !alike(doc, (was.as_ref(), Some(&start)), (now.as_ref(), None))?;
    }
    let shown = left.iter().filter(|(_, shown)| **shown);
    let cells: BTreeSet<_> = shown
        .map(|((row, field), _)| (row, values::field_of(field)))
        .collect();
    taken.left.cells = cells.len();
    Ok(Ok(taken))
}

fn entry_at(doc: &AutoCommit, entry: &[String], heads: Heads) -> Option<Held> {
    let (key, path) = entry.split_last()?;
    let map = path
        .iter()
        .try_fold(ROOT, |map, key| by_key(doc, &map, key, heads))?;
    held(doc, &map, key, heads)
}

fn entry_of(path: &[Step]) -> Vec<String> {
    path.iter()
        .map_while(|step| match step {
            Step::Key(key) => Some(key.clone()),
            Step::Item(..) => None,
        })
        .collect()
}

pub(crate) fn restore(
    doc: &mut AutoCommit,
    (document, gone): (&Document, &Gone),
    then: Vec<ChangeHash>,
) -> Result<Vec<CopiedRun>, Error> {
    let mut since = doc.get_changes(&then);
    since.retain(|change| !root_map::is_fixed(&change.hash()));
    let heads = (then, doc.get_heads());
    let inverse = Inverse::of(
        doc,
        (document, gone),
        &since,
        heads,
        (&Others::default(), &Copies::none()),
        &mut Left::new(),
    )?;
    let made = inverse
        .map(|inverse| inverse.write(doc, gone))
        .ok()
        .transpose()?;
    Ok(made.unwrap_or_default().noted(document))
}

type Cell = (String, String);
type Left = BTreeMap<Cell, bool>;

fn cell(path: &[Step], key: &str) -> Option<Cell> {
    let (field, row) = match path {
        [row @ .., Step::Key(cells)] if row.len() == 4 && cells == database::CELLS => (key, row),
        row => (key.strip_prefix(MARK)?, row),
    };
    let [
        Step::Key(blocks),
        Step::Key(_),
        Step::Key(rows),
        Step::Key(row),
    ] = row
    else {
        return None;
    };
    (blocks == model::BLOCKS && rows == database::ROWS).then(|| (row.clone(), field.to_owned()))
}

fn kept_together(doc: &AutoCommit, path: &[Step], field: &str, heads: [Heads; 3]) -> Vec<String> {
    let name = values::field_of(field);
    let one_value = match path {
        [_, Step::Key(table), ..] => {
            database::holds(doc, &BlockId::stored(table), &FieldId::stored(name))
                .is_ok_and(|(kind, several)| values::holds_values(kind) && !several)
        }
        _ => false,
    };
    if !one_value {
        return vec![field.to_owned()];
    }
    let mut keys = BTreeSet::new();
    for heads in heads {
        let row = by_keys(doc, path, heads);
        let Some(cells) = row.and_then(|row| by_key(doc, &row, database::CELLS, heads)) else {
            continue;
        };
        let all = match heads {
            Some(heads) => doc.keys_at(&cells, heads),
            None => doc.keys(&cells),
        };
        keys.extend(all.filter(|key| values::field_of(key) == name));
    }
    keys.into_iter().collect()
}

fn changed_since(
    doc: &AutoCommit,
    touched: &BTreeMap<ObjId, Touched>,
    (before, after): (&[ChangeHash], &[ChangeHash]),
    copies: &Copies,
    left: &mut Left,
) -> Settled<()> {
    for (id, found) in touched.iter().filter(|(_, found)| !found.made) {
        for key in &found.keys {
            let Some((row, field)) = cell(&found.path, key) else {
                continue;
            };
            let (was, made) = (
                held(doc, id, key, Some(before)),
                held(doc, id, key, Some(after)),
            );
            let path = &found.path[..4];
            if by_keys(doc, path, None).is_none() {
                continue;
            }
            if alike(
                doc,
                (was.as_ref(), Some(before)),
                (made.as_ref(), Some(after)),
            )? {
                continue;
            }
            let lives = |heads| {
                let row = by_keys(doc, path, heads);
                let deleted = row.and_then(|row| held(doc, &row, model::DELETED, heads));
                deleted == Some(Held::Scalar(false.into()))
            };
            let together = kept_together(doc, path, &field, [Some(before), Some(after), None]);
            let mark = format!("{MARK}{field}");
            let parts = |heads| -> Vec<Option<Held>> {
                let row = by_keys(doc, path, heads);
                let cells = (row.as_ref()).and_then(|row| by_key(doc, row, database::CELLS, heads));
                let cell = |key: &String| held(doc, cells.as_ref()?, key, heads);
                let mark = row.as_ref().and_then(|row| held(doc, row, &mark, heads));
                together.iter().map(cell).chain([mark]).collect()
            };
            let (then, there) = (lives(Some(before)), lives(None));
            let gone = then && lives(Some(after)) && !there;
            let (mut changed, mut back) = (gone, !gone);
            let now = parts(None);
            for (was, now) in parts(Some(before)).iter().zip(&now) {
                back = back && alike(doc, (was.as_ref(), Some(before)), (now.as_ref(), None))?;
            }
            for (made, now) in parts(Some(after)).iter().zip(&now) {
                let made = (made.as_ref(), after);
                match unchanged(doc, made, now.as_ref(), copies)? {
                    Ok(unchanged) => changed |= !unchanged,
                    Err(open) => return Ok(Err(open)),
                }
            }
            if changed && !back {
                let keys = together.into_iter().chain([field]);
                left.extend(keys.map(|key| ((row.clone(), key), then || there)));
            }
        }
    }
    Ok(Ok(()))
}

fn is_draft(path: &[Step], key: &str) -> bool {
    match path {
        [] => key == app_draft::DRAFT,
        [Step::Key(map)] => map == app_draft::DRAFTS,
        _ => false,
    }
}

fn always_there(map: &ObjId, key: &str) -> bool {
    if *map == ROOT {
        root_map::is_name(key)
    } else {
        entry_map::NAMES.contains(&key)
    }
}

pub(crate) const HIDDEN: Held = Held::Scalar(ScalarValue::Boolean(true));

fn returned(doc: &AutoCommit, (was, here): (&ObjId, &ObjId), before: &[ChangeHash]) -> bool {
    held(doc, was, model::DELETED, Some(before)) == Some(HIDDEN)
        && held(doc, here, model::DELETED, None) == Some(Held::Scalar(ScalarValue::Boolean(false)))
}

struct Inverse {
    entries: BTreeSet<Vec<String>>,
    texts: usize,
    blocks: usize,
    maps: Vec<(ObjId, String, Option<Held>)>,
    sequences: Vec<(ObjId, Rewrite)>,
    before: Vec<ChangeHash>,
    after: Vec<ChangeHash>,
}

impl Inverse {
    fn of(
        doc: &AutoCommit,
        (document, gone): (&Document, &Gone),
        changes: &[Change],
        (before, after): (Vec<ChangeHash>, Vec<ChangeHash>),
        (others, copies): (&Others, &Copies),
        left: &mut Left,
    ) -> Settled<Self> {
        let mut touched = touched(doc, changes);
        let staying = Staying::of(
            doc,
            document,
            &entries_in(&touched),
            (&before, &after),
            (others, copies),
        )?;
        let staying = match staying {
            Ok(staying) => staying,
            Err(open) => return Ok(Err(open)),
        };
        touched.retain(|_, found| {
            found
                .keys
                .retain(|key| !stays(document, gone, &found.path, key));
            let path = entry_of(&found.path);
            if let [map, rest @ ..] = &path[..] {
                match rest {
                    [] => found.keys.retain(|id| !staying.holds(map, id)),
                    [id, ..] if staying.holds(map, id) => return false,
                    _ => {}
                }
            }
            !found.keys.is_empty() || found.items && !stays(document, gone, &found.path, "")
        });
        let mut aligned: HashMap<&ObjId, Aligned> = HashMap::new();
        for (id, found) in &touched {
            let mut sequences = Vec::new();
            if found.items && !found.made {
                sequences.push((&found.path[..], id));
            }
            for (at, step) in found.path.iter().enumerate() {
                if let Step::Item(sequence, _) = step {
                    sequences.push((&found.path[..at], sequence));
                }
            }
            for (path, sequence) in sequences {
                if !aligned.contains_key(sequence) {
                    let found = align(doc, path, sequence, (&before, &after), copies)?;
                    aligned.insert(sequence, found);
                }
            }
        }
        if let Some(open) = aligned.values_mut().find_map(|aligned| aligned.open.take()) {
            return Ok(Err(open));
        }
        let idle = idle(doc, &touched, (&before, &after), &aligned)?;
        let heads = (&before[..], &after[..]);
        if let Err(open) = changed_since(doc, &touched, heads, copies, left)? {
            return Ok(Err(open));
        }
        let blocks = staying.blocks();
        let mut entries = staying.paths();
        let mut maps = staying.maps;
        for (id, found) in touched.iter().filter(|(_, found)| !found.keys.is_empty()) {
            if idle.iter().any(|path| found.path.starts_with(path)) {
                continue;
            }
            let then = |heads| walk(doc, &found.path, Some(heads), &aligned).as_ref() == Some(id);
            if !then(&after) {
                continue;
            }
            let Some(here) = walk(doc, &found.path, None, &aligned) else {
                continue;
            };
            match copies.same(doc, &here, id) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(open) => return Ok(Err(open)),
            }
            if found.made && (placed(doc, document, &found.path) || concealed(doc, &found.path)) {
                continue;
            }
            if sets_removed_line(doc, found, &here) {
                continue;
            }
            for key in &found.keys {
                if cell(&found.path, key).is_some_and(|cell| left.contains_key(&cell)) {
                    continue;
                }
                if idle.contains(&under(&found.path, key)) {
                    continue;
                }
                let made = held(doc, id, key, Some(&after));
                let was = held(doc, id, key, Some(&before));
                if !found.made && was == made {
                    continue;
                }
                if key == model::LOST && was.is_none() && returned(doc, (id, &here), &before) {
                    entries.insert(entry_of(&under(&found.path, model::DELETED)));
                    maps.push((here.clone(), model::DELETED.to_owned(), Some(HIDDEN)));
                    continue;
                }
                if key == model::DELETED
                    && was == Some(HIDDEN)
                    && held(doc, id, model::LOST, Some(&before)).is_none()
                    && model::is_lost(doc, &here)
                {
                    entries.insert(entry_of(&under(&found.path, model::LOST)));
                    maps.push((here.clone(), model::LOST.to_owned(), None));
                    continue;
                }
                let now = held(doc, &here, key, None);
                let hides = |obj, heads| held(doc, obj, model::DELETED, heads) == Some(HIDDEN);
                let shown = key == model::LOST && was.is_some() && !hides(id, Some(&after[..]));
                if shown && now.is_none() && hides(&here, None) {
                    continue;
                }
                let lost = |obj, heads| held(doc, obj, model::LOST, heads).is_some();
                let waited = key == model::DELETED
                    && was != Some(HIDDEN)
                    && lost(id, Some(&after[..]))
                    && now == Some(HIDDEN);
                if waited && !lost(&here, None) {
                    continue;
                }
                let made = (made.as_ref(), &after[..]);
                let unchanged = match unchanged(doc, made, now.as_ref(), copies)? {
                    Ok(unchanged) => unchanged,
                    Err(open) => return Ok(Err(open)),
                };
                let newer_draft =
                    is_draft(&found.path, key) && app_draft::other_begun_since(doc, key, &after);
                if !unchanged {
                    let returned = (was.as_ref(), Some(&before[..]));
                    if !found.made && !newer_draft && alike(doc, returned, (now.as_ref(), None))? {
                        continue;
                    }
                    return Err(Error::Conflict);
                }
                if !found.made && was.is_some() && newer_draft {
                    return Err(Error::Conflict);
                }
                if !found.made {
                    if key == model::DELETED && was != Some(HIDDEN) {
                        let marks = [model::LOST, model::UNDONE].into_iter();
                        let stale = marks.filter(|mark| held(doc, &here, mark, None).is_some());
                        maps.extend(stale.map(|mark| (here.clone(), mark.to_owned(), None)));
                    }
                    entries.insert(entry_of(&under(&found.path, key)));
                    maps.push((here.clone(), key.clone(), was));
                }
            }
        }
        let mut texts = 0;
        let mut sequences = staying.sequences;
        for (id, found) in &touched {
            if found.items
                && !found.made
                && let Some(aligned) = aligned.get(id)
                && let Some(here) = &aligned.here
                && by_keys(doc, &found.path, Some(&before)).as_ref() == Some(id)
                && by_keys(doc, &found.path, Some(&after)).as_ref() == Some(id)
            {
                entries.insert(entry_of(&found.path));
                let (rewrite, left) = aligned.rewrite();
                texts += left;
                sequences.push((here.clone(), rewrite));
            }
        }
        Ok(Ok(Self {
            entries,
            texts,
            blocks,
            maps,
            sequences,
            before,
            after,
        }))
    }

    fn write(self, doc: &mut AutoCommit, gone: &Gone) -> Result<Made, Error> {
        let mut copies = Made::default();
        for (map, key, value) in self.maps {
            let shared = by_key(doc, &map, &key, None).filter(|_| always_there(&map, &key));
            match value {
                Some(Held::Object(_, from)) if let Some(shared) = shared => {
                    refill(doc, &shared, from, &self.before, &mut copies)?;
                }
                Some(value) => put(doc, &map, &key, value, &self.before, &mut copies)?,
                None => leave(doc, &map, &key, &self.after, gone)?,
            }
        }
        for (sequence, rewrite) in self.sequences {
            rewrite.write(doc, &sequence, &self.before, &mut copies)?;
        }
        Ok(copies)
    }
}

fn sets_removed_line(doc: &AutoCommit, found: &Touched, here: &ObjId) -> bool {
    let line = matches!(&found.path[..], [_, _, Step::Key(lines), _] if lines == LINES);
    line && !found.keys.contains(model::DELETED)
        && held(doc, here, model::DELETED, None) == Some(HIDDEN)
}

fn concealed(doc: &AutoCommit, path: &[Step]) -> bool {
    let within = (1..=path.len()).filter_map(|end| by_keys(doc, &path[..end], None));
    within
        .into_iter()
        .any(|map| held(doc, &map, model::DELETED, None) == Some(Held::Scalar(true.into())))
}

fn placed(doc: &AutoCommit, document: &Document, path: &[Step]) -> bool {
    match (document, path) {
        (Document::Workspace | Document::Area(_), [_, _, ..]) => true,
        (Document::Table(_), [_, _, _, _, ..]) => {
            by_keys(doc, &path[..4], None).is_some_and(|row| {
                held(doc, &row, model::WRITTEN, None) == Some(Held::Scalar(true.into()))
                    || held(doc, &row, row_move::CAME_FROM, None).is_some()
            })
        }
        _ => false,
    }
}

fn leave(
    doc: &mut AutoCommit,
    map: &ObjId,
    key: &str,
    after: &[ChangeHash],
    gone: &Gone,
) -> Result<(), Error> {
    let entries = by_key(doc, map, key, None).filter(|_| always_there(map, key));
    let (Some(entries), Some(made)) = (entries, by_key(doc, map, key, Some(after))) else {
        return patch::remove(doc, map, key);
    };
    for id in doc.keys_at(&made, after).collect::<Vec<_>>() {
        if !gone.iter().any(|(on, held)| *on == key && *held == id) {
            patch::remove(doc, &entries, &id)?;
        }
    }
    Ok(())
}

fn refill(
    doc: &mut AutoCommit,
    map: &ObjId,
    from: ObjId,
    before: &[ChangeHash],
    copies: &mut Made,
) -> Result<(), Error> {
    let was: BTreeMap<String, Held> = fields(doc, &from, Some(before)).into_iter().collect();
    for gone in doc.keys(map).collect::<Vec<_>>() {
        if !was.contains_key(&gone) {
            doc.delete(map, gone)?;
        }
    }
    for (key, value) in was {
        let now = held(doc, map, &key, None);
        if !alike(doc, (Some(&value), Some(before)), (now.as_ref(), None))? {
            put(doc, map, &key, value, before, copies)?;
        }
    }
    if from != *map {
        copies.0.push((from, map.clone()));
    }
    Ok(())
}

fn walk(
    doc: &AutoCommit,
    path: &[Step],
    heads: Heads,
    aligned: &HashMap<&ObjId, Aligned>,
) -> Option<ObjId> {
    path.iter().try_fold(ROOT, |map, step| match step {
        Step::Key(key) => by_key(doc, &map, key, heads),
        Step::Item(sequence, item) => {
            let aligned = aligned.get(sequence)?;
            if heads.is_some() {
                aligned.made(item).then(|| item.clone())
            } else {
                aligned.standing(item).cloned()
            }
        }
    })
}

fn under(path: &[Step], key: &str) -> Vec<Step> {
    let key = Step::Key(key.to_owned());
    path.iter().cloned().chain([key]).collect()
}

fn idle(
    doc: &AutoCommit,
    touched: &BTreeMap<ObjId, Touched>,
    (before, after): (&[ChangeHash], &[ChangeHash]),
    aligned: &HashMap<&ObjId, Aligned>,
) -> Result<Vec<Vec<Step>>, Error> {
    let mut idle = Vec::new();
    for (id, found) in touched.iter().filter(|(_, found)| !found.made) {
        let here = walk(doc, &found.path, None, aligned);
        for key in &found.keys {
            let (was, made) = (
                held(doc, id, key, Some(before)),
                held(doc, id, key, Some(after)),
            );
            let (then, since) = ((was.as_ref(), Some(before)), (made.as_ref(), Some(after)));
            if was == made || !alike(doc, then, since)? {
                continue;
            }
            let now = here.as_ref().and_then(|here| held(doc, here, key, None));
            if !alike(doc, since, (now.as_ref(), None))? {
                idle.push(under(&found.path, key));
            }
        }
    }
    Ok(idle)
}

fn unchanged(
    doc: &AutoCommit,
    (made, after): (Option<&Held>, &[ChangeHash]),
    now: Option<&Held>,
    copies: &Copies,
) -> Settled<bool> {
    let same = match (made, now) {
        (Some(Held::Object(_, made)), Some(Held::Object(_, now))) => copies.same(doc, made, now),
        _ => Ok(false),
    };
    if matches!(same, Ok(true)) || alike(doc, (made, Some(after)), (now, None))? {
        return Ok(Ok(true));
    }
    Ok(same)
}
