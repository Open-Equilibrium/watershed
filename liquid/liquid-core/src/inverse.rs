use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::Transactable;
use automerge::{AutoCommit, Change, ChangeHash, ObjId, Prop, ROOT, ReadDoc};

use crate::ai_mark::{beside_cell, is_open_mark, keys_beside};
use crate::copies::{Copies, Heads, Held, Made, Open, Units, alike, fields, pair_copies, places};
use crate::inverse_sequence::{Aligned, Rewrite, put};
use crate::patch::{self, object};
use crate::{
    BlockId, CopiedRun, Document, Error, FieldId, FieldKind, automation, database, model,
    section_value, values,
};
use crate::{app_draft, entry_map, root_map};

type Settled<T> = Result<Result<T, Open>, Error>;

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

fn held(doc: &AutoCommit, map: &ObjId, key: &str, heads: Heads) -> Option<Held> {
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

fn by_key(doc: &AutoCommit, map: &ObjId, key: &str, heads: Heads) -> Option<ObjId> {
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

#[derive(Default)]
pub(crate) struct Taken {
    pub(crate) copied: Vec<CopiedRun>,
    pub(crate) changed: bool,
    pub(crate) left: usize,
}

impl Taken {
    pub(crate) fn unwritten(&self) -> Error {
        if self.left > 0 {
            Error::Conflict
        } else {
            Error::NoChange
        }
    }
}

pub(crate) fn take_back(
    doc: &mut AutoCommit,
    document: &Document,
    changes: &[Change],
    copies: &Copies,
) -> Settled<Taken> {
    let start = doc.get_heads();
    let mut taken = Taken::default();
    let mut left = Left::new();
    let mut entries: BTreeSet<Vec<String>> = BTreeSet::new();
    let runs = runs(changes);
    for run in runs.iter().rev() {
        let heads = (run[0].deps().to_vec(), vec![run[run.len() - 1].hash()]);
        let inverse = if taken.copied.is_empty() {
            Inverse::of(doc, run, heads, copies, &mut left)?
        } else {
            let mut copies = copies.clone();
            taken.copied.iter().for_each(|run| copies.follow_newer(run));
            Inverse::of(doc, run, heads, &copies, &mut left)?
        };
        let inverse = match inverse {
            Ok(inverse) => inverse,
            Err(open) => return Ok(Err(open)),
        };
        entries.extend(inverse.entries.iter().cloned());
        taken.copied.extend(inverse.write(doc)?.noted(document));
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
    taken.left = cells.len();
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
    document: &Document,
    then: Vec<ChangeHash>,
) -> Result<Vec<CopiedRun>, Error> {
    let mut since = doc.get_changes(&then);
    since.retain(|change| !root_map::is_fixed(&change.hash()));
    let heads = (then, doc.get_heads());
    let inverse = Inverse::of(doc, &since, heads, &Copies::none(), &mut Left::new())?;
    let made = inverse.map(|inverse| inverse.write(doc)).ok().transpose()?;
    Ok(made.unwrap_or_default().noted(document))
}

type Cell = (String, String);
type Left = BTreeMap<Cell, bool>;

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

fn chosen_at_once(
    doc: &AutoCommit,
    (cells, path): (&ObjId, &[Step]),
    key: &str,
    before: &[ChangeHash],
) -> Vec<String> {
    let of_cells = matches!(path.last(), Some(Step::Key(map)) if map == database::CELLS);
    let values = match of_cells {
        true => doc.get_all_at(cells, key, before).unwrap_or_default(),
        false => Vec::new(),
    };
    let kind = || kind_of(doc, path, key, Some(before));
    if values.len() < 2 || !matches!(kind(), Some(FieldKind::Select | FieldKind::Link)) {
        return Vec::new();
    }
    let chosen = values.iter().filter_map(|(value, _)| value.as_str());
    chosen.map(|chosen| format!("{key}/{chosen}")).collect()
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
            let whole = !rows.several(doc, path, values::field_of(&field));
            let place = (row.clone(), values::field_of(&field).to_owned());
            if whole && !settled.insert(place) {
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
                let cell = |key: &String| held(doc, cells.as_ref()?, key, heads);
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
            let converted = was.is_some() && rows.converted(doc, path, of, after);
            let (mut changed, mut back) = (gone || converted, !gone);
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
                let marked = beside.iter().filter_map(|key| beside_cell(key));
                let marked: Vec<String> = marked.map(str::to_owned).collect();
                left.extend(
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

fn stays(map: &ObjId, key: &str) -> bool {
    if *map == ROOT {
        root_map::is_name(key)
    } else {
        entry_map::NAMES.contains(&key)
    }
}

struct Inverse {
    entries: BTreeSet<Vec<String>>,
    maps: Vec<(ObjId, String, Option<Held>)>,
    sequences: Vec<(ObjId, Rewrite)>,
    before: Vec<ChangeHash>,
}

impl Inverse {
    fn of(
        doc: &AutoCommit,
        changes: &[Change],
        (before, after): (Vec<ChangeHash>, Vec<ChangeHash>),
        copies: &Copies,
        left: &mut Left,
    ) -> Settled<Self> {
        let mut touched = touched(doc, changes);
        touched.retain(|_, found| {
            found.keys.remove(section_value::REGISTRY);
            found.keys.retain(|key| !patch::is_mark_key(key));
            !matches!(found.path.first(), Some(Step::Key(key)) if key == section_value::REGISTRY)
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
        let mut entries = BTreeSet::new();
        let mut maps = Vec::new();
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
                let now = held(doc, &here, key, None);
                let empty =
                    |held: &Option<Held>| held.as_ref().is_none_or(|held| is_open(key, held));
                if made != now && empty(&made) && empty(&now) && beside_cell(key).is_some() {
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
                let newer_draft = is_draft(&found.path, key) && app_draft::begun_since(doc, &after);
                if !unchanged {
                    if is_last_run(&found.path, key) {
                        continue;
                    }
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
                    entries.insert(entry_of(&under(&found.path, key)));
                    let place = (id, &found.path[..]);
                    for chosen in chosen_at_once(doc, place, key, &before) {
                        maps.push((here.clone(), chosen, Some(Held::Scalar(true.into()))));
                    }
                    maps.push((here.clone(), key.clone(), was));
                }
            }
        }
        let mut sequences = Vec::new();
        for (id, found) in &touched {
            if found.items
                && !found.made
                && let Some(aligned) = aligned.get(id)
                && let Some(here) = &aligned.here
                && by_keys(doc, &found.path, Some(&before)).as_ref() == Some(id)
                && by_keys(doc, &found.path, Some(&after)).as_ref() == Some(id)
            {
                entries.insert(entry_of(&found.path));
                sequences.push((here.clone(), aligned.rewrite()));
            }
        }
        Ok(Ok(Self {
            entries,
            maps,
            sequences,
            before,
        }))
    }

    fn write(self, doc: &mut AutoCommit) -> Result<Made, Error> {
        let mut copies = Made::default();
        for (map, key, value) in self.maps {
            let shared = by_key(doc, &map, &key, None).filter(|_| stays(&map, &key));
            match value {
                Some(Held::Object(_, from)) if let Some(shared) = shared => {
                    refill(doc, &shared, from, &self.before, &mut copies)?;
                }
                Some(value) => put(doc, &map, &key, value, &self.before, &mut copies)?,
                None => match shared {
                    Some(shared) => {
                        for entry in doc.keys(&shared).collect::<Vec<_>>() {
                            doc.delete(&shared, entry)?;
                        }
                    }
                    _ if doc.get(&map, key.as_str())?.is_some() => {
                        doc.delete(&map, key.as_str())?;
                    }
                    _ => {}
                },
            }
        }
        for (sequence, rewrite) in self.sequences {
            rewrite.write(doc, &sequence, &self.before, &mut copies)?;
        }
        Ok(copies)
    }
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
