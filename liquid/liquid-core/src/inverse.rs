use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::Transactable;
use automerge::{AutoCommit, Change, ChangeHash, ObjId, ObjType, Prop, ROOT, ReadDoc, ScalarValue};

use crate::ai_mark::{
    AiMark, Choice, MARK, MarkState, NOT_SORTED, beside_cell, is_open_mark, keys_beside,
};
use crate::calculation::LINES;
use crate::copies::{Copies, Heads, Held, Made, Open, Units, alike, fields, pair_copies, places};
use crate::inverse_sequence::{Aligned, Rewrite, put};
use crate::inverse_staying::{Others, Staying};
use crate::patch::{self, object};
use crate::sort_key::{compare, usable};
use crate::source::SOURCES;
use crate::{
    BlockId, CopiedRun, Document, Error, FieldId, FieldKind, automation, connection, database,
    link_index, model, numbering, row_move, section_value, values,
};
use crate::{app_draft, entry_map, root_map};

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

#[derive(Clone, Default)]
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

fn moved_away(
    document: &Document,
    gone: &Gone,
    touched: &BTreeMap<ObjId, Touched>,
) -> BTreeMap<ObjId, Touched> {
    let mut away = BTreeMap::new();
    if matches!(document, Document::Table(_)) && !gone.is_empty() {
        let of = touched
            .iter()
            .filter(|(_, found)| stays(document, gone, &found.path, ""));
        away.extend(of.map(|(id, found)| (id.clone(), found.clone())));
    }
    away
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
    ends: bool,
) -> Settled<Taken> {
    let start = doc.get_heads();
    let mut taken = Taken::default();
    let mut left = Left {
        ends,
        ..Left::default()
    };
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
    let shown = left.cells.iter().filter(|(_, shown)| **shown);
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
    let heads = (then.clone(), doc.get_heads());
    let inverse = Inverse::of(
        doc,
        (document, gone),
        &since,
        heads,
        (&Others::default(), &Copies::none()),
        &mut Left::default(),
    )?;
    let made = inverse.ok().map(|mut inverse| {
        let marks = inverse.maps.iter();
        let beside: Vec<_> = marks
            .filter_map(|(row, key, _)| {
                let field = key.strip_prefix(MARK)?;
                let cells = by_key(doc, row, database::CELLS, None)?;
                let several = doc.get_all(&cells, field).ok()?.len() > 1;
                let was = shown_in(doc, &cells, field, Some(&then)).filter(|_| several)?;
                Some((cells, field.to_owned(), Some(was)))
            })
            .collect();
        inverse.maps.extend(beside);
        for (_, key, was) in &mut inverse.maps {
            was.take_if(|was| is_open(key, was));
        }
        inverse.maps.retain(|(map, key, was)| {
            let is_mark = beside_cell(key).is_some() && was.is_none();
            !is_mark || !is_open_or_empty(key, held(doc, map, key, None).as_ref())
        });
        inverse.write(doc, gone)
    });
    let made = made.transpose()?;
    Ok(made.unwrap_or_default().noted(document))
}

type Cell = (String, String);

#[derive(Default)]
struct Left {
    ends: bool,
    cells: BTreeMap<Cell, bool>,
    changed: HashSet<Cell>,
}

fn cell(path: &[Step], key: &str) -> Option<Cell> {
    let (field, row) = match path {
        [row @ .., Step::Key(cells)] if row.len() == 4 && cells == database::CELLS => (key, row),
        row => (beside_cell(key)?, row),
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

fn keys_of(doc: &AutoCommit, map: Option<&ObjId>, heads: Heads) -> Vec<String> {
    match (map, heads) {
        (None, _) => Vec::new(),
        (Some(map), Some(heads)) => doc.keys_at(map, heads).collect(),
        (Some(map), None) => doc.keys(map).collect(),
    }
}

fn is_open(key: &str, held: &Held) -> bool {
    matches!(held, Held::Scalar(value) if value.as_str().is_some_and(|mark| is_open_mark(key, mark)))
}

fn is_open_or_empty(key: &str, held: Option<&Held>) -> bool {
    held.is_none_or(|held| is_open(key, held))
}

fn kind_of(doc: &AutoCommit, path: &[Step], field: &str, heads: Heads) -> Option<FieldKind> {
    let [Step::Key(blocks), Step::Key(table), ..] = path else {
        return None;
    };
    let entry = [blocks, table, database::FIELDS, field].map(|key| Step::Key(key.to_owned()));
    match held(doc, &by_keys(doc, &entry, heads)?, model::KIND, heads)? {
        Held::Scalar(name) => database::kind(name.as_str()),
        Held::Object(..) => None,
    }
}

pub(crate) fn shown_in(doc: &AutoCommit, map: &ObjId, key: &str, heads: Heads) -> Option<Held> {
    let parents = match heads {
        Some(heads) => doc.parents_at(map, heads),
        None => doc.parents(map),
    };
    let mut path = Vec::new();
    for parent in parents.ok()? {
        let Prop::Map(key) = parent.prop else {
            return None;
        };
        path.push(Step::Key(key));
    }
    path.reverse();
    shown(doc, (map, &path), key, heads)
}

fn shown(
    doc: &AutoCommit,
    (map, path): (&ObjId, &[Step]),
    key: &str,
    heads: Heads,
) -> Option<Held> {
    let [table @ .., Step::Key(cells)] = path else {
        return held(doc, map, key, heads);
    };
    if table.len() != 4 || cells != database::CELLS {
        return held(doc, map, key, heads);
    }
    let found = match heads {
        Some(heads) => doc.get_all_at(map, key, heads),
        None => doc.get_all(map, key),
    };
    let mut chosen: Vec<Held> = Vec::new();
    for (value, _) in found.ok()?.into_iter().rev() {
        let automerge::Value::Scalar(value) = value else {
            return held(doc, map, key, heads);
        };
        chosen.push(Held::Scalar(value.into_owned()));
    }
    if chosen.len() > 1 {
        let row = by_keys(doc, table, heads)?;
        if let Some(Held::Scalar(mark)) = held(doc, &row, &format!("{MARK}{key}"), heads)
            && let Some(filled) = mark.as_str().and_then(filled_by)
            && chosen.iter().any(|chosen| *chosen != filled)
        {
            chosen.retain(|chosen| *chosen != filled);
        }
        let spot = |chosen| (place_of(doc, path, (key, &chosen), heads), chosen);
        let mut placed: Vec<_> = chosen.into_iter().map(spot).collect();
        placed.sort_by(|(one, _), (other, _)| match (one, other) {
            (Some((one, a)), Some((other, b))) => {
                compare((one.as_deref(), a), (other.as_deref(), b))
            }
            _ => one.is_none().cmp(&other.is_none()),
        });
        return placed.into_iter().next().map(|(_, chosen)| chosen);
    }
    chosen.into_iter().next()
}

fn filled_by(mark: &str) -> Option<Held> {
    let mark: AiMark = serde_json::from_str(mark).ok()?;
    match mark.state {
        MarkState::Filled(Choice::Option(option)) => Some(Held::Scalar(option.as_str().into())),
        MarkState::Filled(Choice::Checked(checked)) => Some(Held::Scalar(checked.into())),
        _ => None,
    }
}

fn place_of(
    doc: &AutoCommit,
    path: &[Step],
    (field, chosen): (&str, &Held),
    heads: Heads,
) -> Option<(Option<String>, String)> {
    let Held::Scalar(chosen) = chosen else {
        return None;
    };
    let chosen = chosen.as_str()?.to_owned();
    match kind_of(doc, path, field, heads)? {
        FieldKind::Link => Some((None, chosen)),
        FieldKind::Select => {
            let mut entry = path[..2].to_vec();
            let below = [database::FIELDS, field, database::OPTIONS, &chosen];
            entry.extend(below.map(|key| Step::Key(key.to_owned())));
            let option = by_keys(doc, &entry, heads)?;
            let sort = match held(doc, &option, model::SORT, heads) {
                Some(Held::Scalar(value)) => usable(value.as_str()).map(str::to_owned),
                _ => None,
            };
            Some((sort, chosen))
        }
        _ => None,
    }
}

#[derive(Default)]
struct Beside {
    cells: BTreeSet<String>,
    marks: BTreeSet<String>,
}

#[derive(Default)]
struct KeysOfRow {
    known: HashMap<Vec<String>, HashMap<String, Beside>>,
    several: HashMap<(String, String), bool>,
    converted: HashMap<(String, String), bool>,
}

impl KeysOfRow {
    fn converted(
        &mut self,
        doc: &AutoCommit,
        path: &[Step],
        name: &str,
        after: &[ChangeHash],
    ) -> bool {
        let [_, Step::Key(table), ..] = path else {
            return false;
        };
        let place = (table.clone(), name.to_owned());
        *self.converted.entry(place).or_insert_with(|| {
            let kind = |heads| kind_of(doc, path, name, heads);
            match (kind(Some(after)), kind(None)) {
                (Some(FieldKind::Text), Some(FieldKind::Number | FieldKind::Date)) => false,
                (then, now) => then != now,
            }
        })
    }

    fn several(&mut self, doc: &AutoCommit, path: &[Step], name: &str) -> bool {
        let [_, Step::Key(table), ..] = path else {
            return true;
        };
        let place = (table.clone(), name.to_owned());
        *self.several.entry(place).or_insert_with(|| {
            database::holds(doc, &BlockId::stored(table), &FieldId::stored(name))
                .map_or(true, |(_, several)| several)
        })
    }

    fn together(
        &mut self,
        doc: &AutoCommit,
        path: &[Step],
        field: &str,
        heads: [Heads; 3],
    ) -> [Vec<String>; 2] {
        let name = values::field_of(field);
        if self.several(doc, path, name) {
            return [vec![field.to_owned()], keys_beside(field).into()];
        }
        let known = self.known.entry(entry_of(path)).or_insert_with(|| {
            let mut found: HashMap<String, Beside> = HashMap::new();
            for heads in heads {
                let row = by_keys(doc, path, heads);
                let cells = (row.as_ref()).and_then(|row| by_key(doc, row, database::CELLS, heads));
                for key in keys_of(doc, cells.as_ref(), heads) {
                    let of = found.entry(values::field_of(&key).to_owned()).or_default();
                    of.cells.insert(key);
                }
                for key in keys_of(doc, row.as_ref(), heads) {
                    if let Some(of) = beside_cell(&key).map(values::field_of) {
                        found.entry(of.to_owned()).or_default().marks.insert(key);
                    }
                }
            }
            found
        });
        let beside = known.get(name);
        let mut cells = beside.map_or_else(BTreeSet::new, |beside| beside.cells.clone());
        cells.insert(field.to_owned());
        let marks = beside.map_or_else(Vec::new, |beside| beside.marks.iter().cloned().collect());
        [cells.into_iter().collect(), marks]
    }
}

fn changed_since(
    doc: &AutoCommit,
    touched: &BTreeMap<ObjId, Touched>,
    (before, after): (&[ChangeHash], &[ChangeHash]),
    copies: &Copies,
    left: &mut Left,
) -> Settled<()> {
    let mut rows = KeysOfRow::default();
    let mut settled = HashSet::new();
    for (id, found) in touched.iter().filter(|(_, found)| !found.made) {
        for key in &found.keys {
            let Some((row, field)) = cell(&found.path, key) else {
                continue;
            };
            let at = (id, &found.path[..]);
            let was = shown(doc, at, key, Some(before));
            let made = shown(doc, at, key, Some(after));
            let path = &found.path[..4];
            if by_keys(doc, path, None).is_none() {
                continue;
            }
            let open = |held: &Option<Held>| is_open_or_empty(key, held.as_ref());
            if beside_cell(key).is_some() && open(&was) && open(&made) {
                continue;
            }
            if alike(
                doc,
                (was.as_ref(), Some(before)),
                (made.as_ref(), Some(after)),
            )? {
                continue;
            }
            let whole = !rows.several(doc, path, values::field_of(&field));
            let part = |of: &str| match whole {
                true => values::field_of(of).to_owned(),
                false => of.to_owned(),
            };
            let place = (row.clone(), part(&field));
            if whole && !settled.insert(place.clone()) {
                continue;
            }
            let lives = |heads| {
                let row = by_keys(doc, path, heads);
                let deleted = row.and_then(|row| held(doc, &row, model::DELETED, heads));
                deleted == Some(Held::Scalar(false.into()))
            };
            let [together, beside] =
                rows.together(doc, path, &field, [Some(before), Some(after), None]);
            let parts = |heads| -> Vec<Option<Held>> {
                let row = by_keys(doc, path, heads);
                let cells = (row.as_ref()).and_then(|row| by_key(doc, row, database::CELLS, heads));
                let under = under(path, database::CELLS);
                let cell = |key: &String| shown(doc, (cells.as_ref()?, &under), key, heads);
                let mark = |key: &String| {
                    let mark = held(doc, row.as_ref()?, key, heads);
                    mark.filter(|mark| !is_open(key, mark))
                };
                (together.iter().map(cell))
                    .chain(beside.iter().map(mark))
                    .collect()
            };
            let (then, there) = (lives(Some(before)), lives(None));
            let gone = then && lives(Some(after)) && !there;
            let of = values::field_of(&field);
            let (was, now) = (parts(Some(before)), parts(None));
            let held_before = was[..together.len()].iter().any(Option::is_some);
            let converted = held_before && rows.converted(doc, path, of, after);
            let (mut changed, mut back) = (gone || converted, !gone);
            let gains = |at: usize, then: &Option<Held>| {
                let note = at.checked_sub(together.len()).map(|at| &beside[at]);
                note.filter(|key| then.is_none() && key.starts_with(NOT_SORTED))
            };
            for (at, (was, now)) in was.iter().zip(&now).enumerate() {
                back = back
                    && (gains(at, was).is_some()
                        || alike(doc, (was.as_ref(), Some(before)), (now.as_ref(), None))?);
            }
            for (at, (made, now)) in parts(Some(after)).iter().zip(&now).enumerate() {
                if gains(at, made).is_some_and(|key| key.ends_with('/')) {
                    continue;
                }
                let made = (made.as_ref(), after);
                match unchanged(doc, made, now.as_ref(), copies)? {
                    Ok(unchanged) => changed |= !unchanged,
                    Err(open) => return Ok(Err(open)),
                }
            }
            changed |= left.changed.contains(&place);
            if changed {
                left.cells
                    .retain(|(at, key), _| *at != row || part(key) != place.1);
                left.changed.insert(place);
            }
            if changed && !back {
                let marked = beside.iter().filter_map(|key| beside_cell(key));
                let marked: Vec<String> = marked.map(str::to_owned).collect();
                left.cells.extend(
                    together
                        .into_iter()
                        .chain(marked)
                        .map(|key| ((row.clone(), key), then || there)),
                );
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

fn is_last_run(path: &[Step], key: &str) -> bool {
    let [Step::Key(map), Step::Key(_)] = path else {
        return false;
    };
    map == automation::AUTOMATIONS && key == automation::LAST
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
        let away = moved_away(document, gone, &touched);
        if let Err(open) = changed_since(doc, &away, (&before, &after), copies, left)? {
            return Ok(Err(open));
        }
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
        let mut kept: Vec<Vec<String>> = Vec::new();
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
                if cell(&found.path, key).is_some_and(|cell| left.cells.contains_key(&cell)) {
                    continue;
                }
                if idle.contains(&under(&found.path, key)) {
                    continue;
                }
                let made = shown(doc, (id, &found.path), key, Some(&after));
                let was = shown(doc, (id, &found.path), key, Some(&before));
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
                let now = shown(doc, (&here, &found.path), key, None);
                let hides = |obj, heads| held(doc, obj, model::DELETED, heads) == Some(HIDDEN);
                let ended = key == model::LOST && was.is_some() && now.is_none();
                if ended && hides(id, Some(&after[..])) != hides(&here, None) {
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
                let open = |held: &Option<Held>| is_open_or_empty(key, held.as_ref());
                let waits = open(&made) && (open(&now) || open(&was));
                if made != now && waits && beside_cell(key).is_some() {
                    if was.as_ref().is_some_and(|was| !is_open(key, was)) {
                        entries.insert(entry_of(&under(&found.path, key)));
                        maps.push((here.clone(), key.clone(), was));
                    }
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
                    if is_last_run(&found.path, key) {
                        continue;
                    }
                    let returned = (was.as_ref(), Some(&before[..]));
                    let returned = (open(&was) && open(&now) && beside_cell(key).is_some())
                        || alike(doc, returned, (now.as_ref(), None))?;
                    if !found.made && !newer_draft && returned {
                        continue;
                    }
                    if !left.ends {
                        return Err(Error::Conflict);
                    }
                    kept.push(entry_of(&under(&found.path, key)));
                    continue;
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
        for stay in &mut kept {
            if let Some(whole) = entries.iter().find(|entry| stay.starts_with(entry)) {
                stay.clone_from(whole);
            }
        }
        for stay in kept {
            entries.remove(&stay);
            let shown = entry_at(doc, &stay, None).is_some_and(|now| !is_deleted(doc, &now));
            let Some((key, path)) = stay.split_last() else {
                continue;
            };
            let map = path
                .iter()
                .try_fold(ROOT, |map, key| by_key(doc, &map, key, None));
            maps.retain(|(at, of, _)| Some(at) != map.as_ref() || of != key);
            left.cells.insert((path.join(" "), key.clone()), shown);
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

fn is_deleted(doc: &AutoCommit, held: &Held) -> bool {
    let Held::Object(ObjType::Map, id) = held else {
        return false;
    };
    self::held(doc, id, model::DELETED, None) == Some(Held::Scalar(true.into()))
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
            let at = (id, &found.path[..]);
            let was = shown(doc, at, key, Some(before));
            let made = shown(doc, at, key, Some(after));
            let (then, since) = ((was.as_ref(), Some(before)), (made.as_ref(), Some(after)));
            if was == made || !alike(doc, then, since)? {
                continue;
            }
            let now = here
                .as_ref()
                .and_then(|here| shown(doc, (here, &found.path), key, None));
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
