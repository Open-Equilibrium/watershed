use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::Transactable;
use automerge::{AutoCommit, Change, ChangeHash, ObjId, ObjType, Prop, ROOT, ReadDoc, ScalarValue};

use crate::ai_mark::{MARK, NOT_SORTED, beside_cell, is_open_mark, keys_beside};
use crate::calculation::LINES;
use crate::copies::{Copies, Heads, Held, Made, Open, Units, alike, fields, pair_copies, places};
use crate::inverse_moment::Moment;
use crate::inverse_sequence::{Aligned, Rewrite, put};
use crate::inverse_shown::{Chosen, hidden, kind_of, path_to, row_of, shown, shown_in};
use crate::inverse_staying::{Others, Staying, cut_again};
use crate::patch::{self, Holders, object};
use crate::review_stand::Order;
use crate::source::SOURCES;
use crate::{
    BlockId, CopiedRun, Document, Error, FieldId, FieldKind, Outside, automation, connection,
    database, link_index, model, numbering, row_move, section_value, values,
};
use crate::{app_draft, conversation, drawing, outside_row, root_map, tab};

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
pub(crate) enum Step {
    Key(String),
    Item(ObjId, ObjId),
}

#[derive(Clone, Default)]
pub(crate) struct Touched {
    pub(crate) path: Vec<Step>,
    made: bool,
    items: bool,
    pub(crate) keys: BTreeSet<String>,
}

pub(crate) fn held(doc: &AutoCommit, map: &ObjId, key: &str, heads: Heads) -> Option<Held> {
    let found = match heads {
        Some(heads) => doc.get_at(map, key, heads),
        None => doc.get(map, key),
    };
    let (value, id) = found.ok().flatten()?;
    Some(Held::read(value, id))
}

pub(crate) fn by_key(doc: &AutoCommit, map: &ObjId, key: &str, heads: Heads) -> Option<ObjId> {
    match held(doc, map, key, heads)? {
        Held::Object(_, id) => Some(id),
        Held::Scalar(_) => None,
    }
}

fn by_keys(doc: &AutoCommit, path: &[Step], heads: Heads) -> Option<ObjId> {
    Moment::of(doc, heads).at(path)
}

pub(crate) fn align(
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

pub(crate) fn touched(doc: &AutoCommit, changes: &[Change]) -> BTreeMap<ObjId, Touched> {
    let mut all: BTreeMap<ObjId, Touched> = BTreeMap::new();
    let mut holders = Holders::default();
    for change in changes {
        for (id, operation) in (change.start_op().get()..).zip(change.decode().operations) {
            let container = object(&operation.obj);
            let entry = all
                .entry(container.clone())
                .or_insert_with_key(|container| {
                    let holders = holders.path(doc, container);
                    let held = holders.iter().skip(1).map(|(object, _)| object);
                    let steps = holders.iter().zip(held.chain([container]));
                    let step = |((holder, prop), held): (&(ObjId, Prop), &ObjId)| match prop {
                        Prop::Map(key) => Step::Key(key.clone()),
                        Prop::Seq(_) => Step::Item(holder.clone(), held.clone()),
                    };
                    Touched {
                        path: steps.map(step).collect(),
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

struct Together<'a> {
    changes: &'a [Change],
    before: Vec<ChangeHash>,
    after: Vec<ChangeHash>,
}

fn runs<'a>(doc: &mut AutoCommit, changes: &'a [Change]) -> Vec<Together<'a>> {
    let mut order: Option<Order> = None;
    let mut runs: Vec<Together> = Vec::new();
    let mut members: HashSet<ChangeHash> = HashSet::new();
    let mut first: Vec<ChangeHash> = Vec::new();
    for (at, change) in changes.iter().enumerate() {
        let deps = change.deps();
        let mut begins = runs.is_empty();
        for dep in deps.iter().filter(|_| at > 0) {
            let known = runs.last().is_some_and(|run| run.before.contains(dep));
            if !known && !members.contains(dep) {
                let order = order.get_or_insert_with(|| Order::of(doc, changes[0].deps()));
                begins |= first.iter().any(|member| order.saw(dep, member));
            }
        }
        if begins {
            let mut unseen = runs.last().map_or_else(Vec::new, |run| run.after.clone());
            if let Some(order) = &order {
                unseen.retain(|head| !deps.iter().any(|dep| dep == head || order.saw(dep, head)));
            }
            members.clear();
            first.clear();
            runs.push(Together {
                changes: &changes[at..at],
                before: unseen.clone(),
                after: unseen,
            });
        }
        if let Some(run) = runs.last_mut() {
            run.changes = &changes[at - run.changes.len()..=at];
            for dep in deps {
                if !members.contains(dep) && !run.before.contains(dep) {
                    run.before.push(*dep);
                }
            }
            run.after.retain(|head| !deps.contains(head));
            run.after.push(change.hash());
        }
        if !deps.iter().any(|dep| members.contains(dep)) {
            first.push(change.hash());
        }
        members.insert(change.hash());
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
    (changes, again): (&[Change], &[Change]),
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
    let mut changes = changes.to_vec();
    changes.sort_by(|one, other| {
        let of = |change: &Change| (change.start_op(), change.actor_id().clone());
        of(one).cmp(&of(other))
    });
    let chosen = Chosen::of(&changes, Some(start.clone()));
    let runs = runs(doc, &changes);
    for run in runs.iter().rev().filter(|run| !begins(run.changes)) {
        let heads = (run.before.clone(), run.after.clone());
        let inverse = if taken.copied.is_empty() {
            Inverse::of(
                doc,
                (document, gone),
                (&chosen, run.changes),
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
                (&chosen, run.changes),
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
    for again in again.iter().rev() {
        let mut copies = copies.clone();
        taken.copied.iter().for_each(|run| copies.follow_newer(run));
        let made = match cut_again(doc, &changes, again, &copies)? {
            Ok(made) => made,
            Err(open) => return Ok(Err(open)),
        };
        taken.copied.extend(made.noted(document));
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
    let path: Vec<Step> = path.iter().cloned().map(Step::Key).collect();
    let then = Moment::of(doc, heads);
    let map = then.at(&path)?;
    shown(&then, (&map, &path), key)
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
    let chosen = Chosen::of(&since, None);
    let inverse = Inverse::of(
        doc,
        (document, gone),
        (&chosen, &since),
        heads,
        (&Others::default(), &Copies::none()),
        &mut Left::default(),
    )?;
    let made = inverse.ok().map(|mut inverse| {
        let marks = inverse.maps.iter();
        let beside: Vec<_> = marks
            .filter_map(|(row, key, _, _)| {
                let field = key.strip_prefix(MARK)?;
                let cells = by_key(doc, row, database::CELLS, None)?;
                let several = doc.get_all(&cells, field).ok()?.len() > 1;
                let was = shown_in(doc, &cells, field, Some(&then)).filter(|_| several)?;
                Some((cells, field.to_owned(), Some(was), false))
            })
            .collect();
        inverse.maps.extend(beside);
        for (_, key, was, _) in &mut inverse.maps {
            was.take_if(|was| is_open(key, was));
        }
        inverse.maps.retain(|(map, key, was, _)| {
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
    shown_again: HashSet<(ObjId, String)>,
}

impl Left {
    fn writes_on(&self, row: &[Step]) -> bool {
        let [
            Step::Key(blocks),
            Step::Key(_),
            Step::Key(rows),
            Step::Key(row),
        ] = row
        else {
            return false;
        };
        blocks == model::BLOCKS
            && rows == database::ROWS
            && (self.changed.iter())
                .chain(self.cells.keys())
                .any(|(at, _)| at == row)
    }
}

fn keeps_mark([was, made, now]: [&Option<Held>; 3], writes: bool) -> bool {
    let state = |held: &Option<Held>| match held {
        Some(Held::Scalar(value)) => outside_row::state_in(value.as_str()?),
        _ => None,
    };
    let (Some(made_as), Some(_)) = (state(made), state(now)) else {
        return false;
    };
    match state(was) {
        None => writes || now != made,
        Some(was) => was == made_as && now != made,
    }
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

fn is_open(key: &str, held: &Held) -> bool {
    matches!(held, Held::Scalar(value) if value.as_str().is_some_and(|mark| is_open_mark(key, mark)))
}

fn is_open_or_empty(key: &str, held: Option<&Held>) -> bool {
    held.is_none_or(|held| is_open(key, held))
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
    fn converted(&mut self, [after, now]: [&Moment; 2], path: &[Step], name: &str) -> bool {
        let [_, Step::Key(table), ..] = path else {
            return false;
        };
        let place = (table.clone(), name.to_owned());
        *self.converted.entry(place).or_insert_with(|| {
            match (kind_of(after, path, name), kind_of(now, path, name)) {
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

    fn together(&mut self, moments: [&Moment; 3], path: &[Step], field: &str) -> [Vec<String>; 2] {
        let name = values::field_of(field);
        if self.several(moments[2].doc, path, name) {
            return [vec![field.to_owned()], keys_beside(field).into()];
        }
        let known = self.known.entry(entry_of(path)).or_insert_with(|| {
            let mut found: HashMap<String, Beside> = HashMap::new();
            for then in moments {
                let row = then.at(path);
                let cells = (row.as_ref()).and_then(|row| then.map(row, database::CELLS));
                for key in cells.iter().flat_map(|cells| then.keys(cells)) {
                    let of = found.entry(values::field_of(&key).to_owned()).or_default();
                    of.cells.insert(key);
                }
                for key in row.iter().flat_map(|row| then.keys(row)) {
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
    touched: &BTreeMap<ObjId, Touched>,
    [before, after, current]: [&Moment; 3],
    copies: &Copies,
    left: &mut Left,
) -> Settled<()> {
    let doc = current.doc;
    let plain = Moment::of(doc, before.heads);
    let mut rows = KeysOfRow::default();
    let mut settled = HashSet::new();
    for (id, found) in touched.iter().filter(|(_, found)| !found.made) {
        for key in &found.keys {
            let Some((row, field)) = cell(&found.path, key) else {
                continue;
            };
            let at = (id, &found.path[..]);
            let was = shown(before, at, key);
            let made = shown(after, at, key);
            let path = &found.path[..4];
            if current.at(path).is_none() {
                continue;
            }
            let open = |held: &Option<Held>| is_open_or_empty(key, held.as_ref());
            if beside_cell(key).is_some() && open(&was) && open(&made) {
                continue;
            }
            let stood = shown(&plain, at, key);
            let made = (made.as_ref(), after.heads);
            if alike(doc, (was.as_ref(), before.heads), made)?
                && alike(doc, (stood.as_ref(), before.heads), made)?
            {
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
            let lives = |then: &Moment| {
                let deleted = then
                    .at(path)
                    .and_then(|row| then.held(&row, model::DELETED));
                deleted == Some(Held::Scalar(false.into()))
            };
            let [together, beside] = rows.together([before, after, current], path, &field);
            let parts = |then: &Moment| -> Vec<Option<Held>> {
                let row = then.at(path);
                let cells = (row.as_ref()).and_then(|row| then.map(row, database::CELLS));
                let under = under(path, database::CELLS);
                let cell = |key: &String| shown(then, (cells.as_ref()?, &under), key);
                let mark = |key: &String| {
                    let mark = then.held(row.as_ref()?, key);
                    mark.filter(|mark| !is_open(key, mark))
                };
                (together.iter().map(cell))
                    .chain(beside.iter().map(mark))
                    .collect()
            };
            let (then, there) = (lives(before), lives(current));
            let gone = then && lives(after) && !there;
            let of = values::field_of(&field);
            let (was, now) = (parts(before), parts(current));
            let held_before = was[..together.len()].iter().any(Option::is_some);
            let converted = held_before && rows.converted([after, current], path, of);
            let (mut changed, mut back) = (gone || converted, !gone);
            let gains = |at: usize, then: &Option<Held>| {
                let note = at.checked_sub(together.len()).map(|at| &beside[at]);
                note.filter(|key| then.is_none() && key.starts_with(NOT_SORTED))
            };
            for (at, (was, now)) in was.iter().zip(&now).enumerate() {
                back = back
                    && (gains(at, was).is_some()
                        || alike(doc, (was.as_ref(), before.heads), (now.as_ref(), None))?);
            }
            for (at, (made, now)) in parts(after).iter().zip(&now).enumerate() {
                if gains(at, made).is_some_and(|key| key.ends_with('/')) {
                    continue;
                }
                let made = (made.as_ref(), after.heads);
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

fn is_draft(path: &[Step]) -> bool {
    matches!(path, [Step::Key(map)] if map == app_draft::DRAFTS)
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
        [drawing::ELEMENTS, conversation::SEEN, tab::TABS].contains(&key)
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
    maps: Vec<(ObjId, String, Option<Held>, bool)>,
    paths: HashMap<ObjId, Vec<Step>>,
    start: Vec<ChangeHash>,
    sequences: Vec<(ObjId, Rewrite)>,
    before: Vec<ChangeHash>,
    after: Vec<ChangeHash>,
}

impl Inverse {
    fn of(
        doc: &AutoCommit,
        (document, gone): (&Document, &Gone),
        (chosen, changes): (&Chosen, &[Change]),
        (before, after): (Vec<ChangeHash>, Vec<ChangeHash>),
        (others, copies): (&Others, &Copies),
        left: &mut Left,
    ) -> Settled<Self> {
        let mut touched = touched(doc, changes);
        let away = moved_away(document, gone, &touched);
        let [then, since, current] = &[
            Moment::before(doc, &before, chosen),
            Moment::of(doc, Some(&after)),
            Moment::of(doc, None),
        ];
        if let Err(open) = changed_since(&away, [then, since, current], copies, left)? {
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
        let idle = idle(&touched, [then, since, current], &aligned)?;
        if let Err(open) = changed_since(&touched, [then, since, current], copies, left)? {
            return Ok(Err(open));
        }
        let blocks = staying.blocks();
        let mut entries = staying.paths();
        let maps = staying.maps.into_iter();
        let mut maps: Vec<_> = maps
            .map(|(map, key, value)| (map, key, value, false))
            .collect();
        let mut paths = HashMap::new();
        let mut kept: Vec<Vec<String>> = Vec::new();
        for (id, found) in touched.iter().filter(|(_, found)| !found.keys.is_empty()) {
            if idle.iter().any(|path| found.path.starts_with(path)) {
                continue;
            }
            if since.walk(&found.path, &aligned).as_ref() != Some(id) {
                continue;
            }
            let Some(here) = current.walk(&found.path, &aligned) else {
                continue;
            };
            match copies.same(doc, &here, id) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(open) => return Ok(Err(open)),
            }
            if found.made && (placed(doc, document, &found.path) || concealed(current, &found.path))
            {
                continue;
            }
            if sets_removed_line(doc, found, &here) {
                continue;
            }
            paths.insert(here.clone(), found.path.clone());
            for key in &found.keys {
                if cell(&found.path, key).is_some_and(|cell| left.cells.contains_key(&cell)) {
                    continue;
                }
                if idle.contains(&under(&found.path, key)) {
                    continue;
                }
                let made = shown(since, (id, &found.path), key);
                let was = (!found.made)
                    .then(|| shown(then, (id, &found.path), key))
                    .flatten();
                let hidden = hidden(then, chosen, (id, &here, &found.path), key);
                let hidden = hidden.filter(|hidden| !is_open(key, hidden));
                if !found.made && was == made && hidden.is_none() {
                    continue;
                }
                if key == model::LOST && was.is_none() && returned(doc, (id, &here), &before) {
                    entries.insert(entry_of(&under(&found.path, model::DELETED)));
                    maps.push((here.clone(), model::DELETED.to_owned(), Some(HIDDEN), false));
                    continue;
                }
                if key == model::DELETED
                    && was == Some(HIDDEN)
                    && held(doc, id, model::LOST, Some(&before)).is_none()
                    && model::is_lost(doc, &here)
                {
                    entries.insert(entry_of(&under(&found.path, model::LOST)));
                    maps.push((here.clone(), model::LOST.to_owned(), None, false));
                    continue;
                }
                let now = shown(current, (&here, &found.path), key);
                if !found.made
                    && database::is_origin(key)
                    && keeps_mark([&was, &made, &now], left.writes_on(&found.path))
                {
                    continue;
                }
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
                        maps.push((here.clone(), key.clone(), was, false));
                    }
                    continue;
                }
                let place = (here.clone(), key.clone());
                let is_shown_again = left.shown_again.contains(&place);
                if is_shown_again && (found.made || hidden.is_some()) {
                    continue;
                }
                let made = (made.as_ref(), Some(&after[..]));
                let unchanged = match unchanged(doc, made, now.as_ref(), copies)? {
                    Ok(unchanged) => unchanged || is_shown_again,
                    Err(open) => return Ok(Err(open)),
                };
                if !found.made && was.as_ref() == made.0 && !unchanged {
                    continue;
                }
                let newer_draft =
                    is_draft(&found.path) && app_draft::other_begun_since(doc, key, &after);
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
                        maps.extend(stale.map(|mark| (here.clone(), mark.to_owned(), None, false)));
                    }
                    entries.insert(entry_of(&under(&found.path, key)));
                    let hides = hidden.is_some();
                    match hides {
                        true => left.shown_again.insert(place),
                        false => left.shown_again.remove(&place),
                    };
                    maps.push((here.clone(), key.clone(), hidden.or(was), hides));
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
            maps.retain(|(at, of, _, _)| Some(at) != map.as_ref() || of != key);
            left.cells.insert((path.join(" "), key.clone()), shown);
        }
        let mut texts = 0;
        let mut sequences = staying.sequences;
        for (id, found) in &touched {
            if found.items
                && !found.made
                && let Some(aligned) = aligned.get(id)
                && let Some(here) = &aligned.here
                && then.at(&found.path).as_ref() == Some(id)
                && since.at(&found.path).as_ref() == Some(id)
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
            paths,
            start: chosen.start.clone().unwrap_or_default(),
            sequences,
            before,
            after,
        }))
    }

    fn outside_again(&mut self, doc: &AutoCommit) -> HashSet<ObjId> {
        let [now, before, start] =
            [None, Some(&self.before[..]), Some(&self.start[..])].map(|at| Moment::of(doc, at));
        let mut rows = HashSet::new();
        let mut writers: BTreeMap<ChangeHash, HashSet<&ObjId>> = BTreeMap::new();
        for (cells, key, value, hidden) in &self.maps {
            if !matches!(
                value,
                Some(Held::Object(..) | Held::Scalar(ScalarValue::Str(_)))
            ) {
                continue;
            }
            let path = (self.paths.entry(cells.clone()))
                .or_insert_with(|| path_to(doc, cells, None).unwrap_or_default());
            let Some(row) = row_of(path) else { continue };
            let then = if *hidden { &start } else { &before };
            let stood = then.at(path).map(|cells| then.standing(&cells, key));
            let by = stood.iter().flatten().map(|(_, by)| doc.hash_for_opid(by));
            match by.collect::<Option<Vec<_>>>().filter(|_| stood.is_some()) {
                Some(by) => by.into_iter().for_each(|by| {
                    writers.entry(by).or_default().insert(cells);
                }),
                None => rows.extend(now.at(row)),
            }
        }
        for (writer, written) in writers {
            let made = [writer];
            let made = Moment::of(doc, Some(&made));
            for row in written
                .iter()
                .filter_map(|cells| row_of(&self.paths[*cells]))
            {
                let keys = made.at(row).map(|row| made.keys(&row));
                if keys.is_none_or(|keys| keys.iter().any(|key| database::is_origin(key))) {
                    rows.extend(now.at(row));
                }
            }
        }
        rows
    }

    fn write(mut self, doc: &mut AutoCommit, gone: &Gone) -> Result<Made, Error> {
        let mut copies = Made::default();
        for row in self.outside_again(doc) {
            database::put_origin(doc, &row, &Outside::shown())?;
        }
        let hides =
            |key: &str, value: &Option<Held>| key == model::DELETED && *value == Some(HIDDEN);
        self.maps
            .sort_by_key(|(_, key, value, _)| !hides(key, value));
        for (map, key, value, hidden) in self.maps {
            let then = if hidden { &self.start } else { &self.before };
            let shared = by_key(doc, &map, &key, None).filter(|_| always_there(&map, &key));
            match value {
                Some(Held::Object(_, from)) if let Some(shared) = shared => {
                    refill(doc, &shared, from, then, &mut copies)?;
                }
                Some(value) => put(doc, &map, &key, value, then, &mut copies)?,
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

fn concealed(now: &Moment, path: &[Step]) -> bool {
    let mut within = (1..=path.len()).filter_map(|end| now.at(&path[..end]));
    within.any(|map| now.held(&map, model::DELETED) == Some(HIDDEN))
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
    touched: &BTreeMap<ObjId, Touched>,
    [before, after, current]: [&Moment; 3],
    aligned: &HashMap<&ObjId, Aligned>,
) -> Result<Vec<Vec<Step>>, Error> {
    let doc = current.doc;
    let mut idle = Vec::new();
    for (id, found) in touched.iter().filter(|(_, found)| !found.made) {
        let here = current.walk(&found.path, aligned);
        for key in &found.keys {
            let at = (id, &found.path[..]);
            let was = shown(before, at, key);
            let made = shown(after, at, key);
            let (then, since) = ((was.as_ref(), before.heads), (made.as_ref(), after.heads));
            if was == made || !alike(doc, then, since)? {
                continue;
            }
            let now = here
                .as_ref()
                .and_then(|here| shown(current, (here, &found.path), key));
            if !alike(doc, since, (now.as_ref(), None))? {
                idle.push(under(&found.path, key));
            }
        }
    }
    Ok(idle)
}

fn unchanged(
    doc: &AutoCommit,
    (made, after): (Option<&Held>, Heads),
    now: Option<&Held>,
    copies: &Copies,
) -> Settled<bool> {
    let same = match (made, now) {
        (Some(Held::Object(_, made)), Some(Held::Object(_, now))) => copies.same(doc, made, now),
        _ => Ok(false),
    };
    if matches!(same, Ok(true)) || alike(doc, (made, after), (now, None))? {
        return Ok(Ok(true));
    }
    Ok(same)
}
