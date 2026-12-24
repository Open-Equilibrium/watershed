use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::RangeInclusive;

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::Transactable;
use automerge::{ActorId, AutoCommit, Change, ChangeHash, ObjId, Prop, ROOT, ReadDoc, ScalarValue};

use crate::calculation::LINES;
use crate::copies::{Copies, Heads, Held, Made, Open, Units, alike, fields, pair_copies, places};
use crate::inverse_moment::Moment;
use crate::inverse_sequence::{Aligned, Rewrite, put};
use crate::inverse_staying::{Others, Staying};
use crate::patch::{self, Holders, object};
use crate::review_stand::{Order, is_later};
use crate::source::SOURCES;
use crate::{
    BlockId, CopiedRun, Document, Error, FieldId, connection, database, link_index, model,
    numbering, row_move, section_value, values,
};
use crate::{app_draft, entry_map, root_map};

pub(crate) const MARK: &str = "ai.";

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

#[derive(Default)]
pub(crate) struct Touched {
    pub(crate) path: Vec<Step>,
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
    Some(held_as(value, id))
}

pub(crate) struct Chosen<'a> {
    made: HashMap<&'a ActorId, Vec<RangeInclusive<u64>>>,
    start: Option<Vec<ChangeHash>>,
}

impl<'a> Chosen<'a> {
    fn of(changes: &'a [Change], start: Option<Vec<ChangeHash>>) -> Self {
        let mut made: HashMap<&ActorId, Vec<RangeInclusive<u64>>> = HashMap::new();
        for change in changes {
            let known = made.entry(change.actor_id()).or_default();
            known.push(change.start_op().get()..=change.max_op());
        }
        Self { made, start }
    }

    fn made(&self, id: &ObjId) -> bool {
        let ObjId::Id(counter, by, _) = id else {
            return false;
        };
        let known = self.made.get(by).into_iter().flatten();
        known.into_iter().any(|made| made.contains(counter))
    }

    fn other_at(
        &self,
        doc: &AutoCommit,
        map: &ObjId,
        key: &str,
        heads: &[ChangeHash],
    ) -> Option<(Held, ObjId)> {
        let all = doc.get_all_at(map, key, heads).ok()?;
        let (value, id) = all.into_iter().rfind(|(_, id)| !self.made(id))?;
        Some((held_as(value, id.clone()), id))
    }

    pub(crate) fn before(
        &self,
        doc: &AutoCommit,
        map: &ObjId,
        key: &str,
        heads: &[ChangeHash],
    ) -> Option<Held> {
        let other = self.other_at(doc, map, key, heads);
        let other = other.map(|(held, _)| held);
        other.or_else(|| held(doc, map, key, Some(heads)))
    }

    fn hidden(
        &self,
        doc: &AutoCommit,
        (then, here): (&ObjId, &ObjId),
        key: &str,
        before: &[ChangeHash],
    ) -> Option<Held> {
        let start = self.start.as_deref()?;
        let (_, shown) = doc.get_at(here, key, start).ok()??;
        let (hidden, by) = self.other_at(doc, here, key, start)?;
        let was = self.other_at(doc, then, key, before);
        let is_hidden = self.made(&shown) && !was.is_some_and(|(_, was)| is_later(&was, &by));
        is_hidden.then_some(hidden)
    }
}

fn held_as(value: automerge::Value, id: ObjId) -> Held {
    match value {
        automerge::Value::Object(kind) => Held::Object(kind, id),
        automerge::Value::Scalar(value) => Held::Scalar(value.into_owned()),
    }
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
    changes: &[Change],
    (others, copies): (&Others, &Copies),
) -> Settled<Taken> {
    let start = doc.get_heads();
    let mut taken = Taken::default();
    let mut left = Left::new();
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
    let chosen = Chosen::of(&since, None);
    let inverse = Inverse::of(
        doc,
        (document, gone),
        (&chosen, &since),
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

fn one_value(doc: &AutoCommit, table: &str, name: &str) -> bool {
    database::holds(doc, &BlockId::stored(table), &FieldId::stored(name))
        .is_ok_and(|(kind, several)| values::holds_values(kind) && !several)
}

struct RowThen<'a> {
    moment: &'a Moment<'a>,
    row: Option<ObjId>,
    cells: Option<ObjId>,
}

impl<'a> RowThen<'a> {
    fn of(moment: &'a Moment<'a>, path: &[Step]) -> Self {
        let row = moment.at(path);
        let cells = (row.as_ref()).and_then(|row| moment.map(row, database::CELLS));
        Self { moment, row, cells }
    }

    fn lives(&self) -> bool {
        let deleted = (self.row.as_ref()).and_then(|row| self.moment.held(row, model::DELETED));
        deleted == Some(Held::Scalar(false.into()))
    }

    fn keys_of(&self, name: &str) -> Vec<String> {
        let (doc, heads) = (self.moment.doc, self.moment.heads);
        let all = self.cells.iter().flat_map(|cells| match heads {
            Some(heads) => doc.keys_at(cells, heads),
            None => doc.keys(cells),
        });
        all.filter(|key| values::field_of(key) == name).collect()
    }

    fn parts(&self, keys: &[String], mark: &str) -> Vec<Option<Held>> {
        let cell = |key: &String| self.moment.held(self.cells.as_ref()?, key);
        let mark = (self.row.as_ref()).and_then(|row| self.moment.held(row, mark));
        keys.iter().map(cell).chain([mark]).collect()
    }
}

fn changed_since(
    touched: &BTreeMap<ObjId, Touched>,
    [before, after, now]: [&Moment; 3],
    copies: &Copies,
    left: &mut Left,
) -> Settled<()> {
    let doc = now.doc;
    let mut single: HashMap<(&str, String), bool> = HashMap::new();
    for (id, found) in touched.iter().filter(|(_, found)| !found.made) {
        let [_, Step::Key(table), ..] = &found.path[..] else {
            continue;
        };
        let mut rows = None;
        for key in &found.keys {
            let Some((row, field)) = cell(&found.path, key) else {
                continue;
            };
            let path = &found.path[..4];
            let [then, made, here] = rows.get_or_insert_with(|| {
                [before, after, now].map(|moment| RowThen::of(moment, path))
            });
            if here.row.is_none() {
                continue;
            }
            let (was, since) = (before.held(id, key), after.held(id, key));
            if alike(
                doc,
                (was.as_ref(), before.heads),
                (since.as_ref(), after.heads),
            )? {
                continue;
            }
            let name = values::field_of(&field);
            let one = single
                .entry((table, name.to_owned()))
                .or_insert_with(|| one_value(doc, table, name));
            let together: Vec<String> = if *one {
                let keys: BTreeSet<_> = [&*then, made, here]
                    .into_iter()
                    .flat_map(|row| row.keys_of(name))
                    .collect();
                keys.into_iter().collect()
            } else {
                vec![field.clone()]
            };
            let parts = |row: &RowThen| row.parts(&together, &format!("{MARK}{field}"));
            let (lived, lives) = (then.lives(), here.lives());
            let gone = lived && made.lives() && !lives;
            let (mut changed, mut back) = (gone, !gone);
            let held = parts(here);
            for (was, now) in parts(then).iter().zip(&held) {
                back = back && alike(doc, (was.as_ref(), before.heads), (now.as_ref(), None))?;
            }
            for (made, now) in parts(made).iter().zip(&held) {
                match unchanged(doc, (made.as_ref(), after.heads), now.as_ref(), copies)? {
                    Ok(unchanged) => changed |= !unchanged,
                    Err(open) => return Ok(Err(open)),
                }
            }
            if changed && !back {
                let keys = together.into_iter().chain([field]);
                left.extend(keys.map(|key| ((row.clone(), key), lived || lives)));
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
    maps: Vec<(ObjId, String, Option<Held>, bool)>,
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
        let then = Moment::before(doc, &before, chosen);
        let since = Moment::of(doc, Some(&after));
        let current = Moment::of(doc, None);
        let idle = idle(&touched, [&then, &since, &current], &aligned)?;
        let moments = [&then, &since, &current];
        if let Err(open) = changed_since(&touched, moments, copies, left)? {
            return Ok(Err(open));
        }
        let blocks = staying.blocks();
        let mut entries = staying.paths();
        let maps = staying.maps.into_iter();
        let mut maps: Vec<_> = maps
            .map(|(map, key, value)| (map, key, value, false))
            .collect();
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
                let was = chosen.before(doc, id, key, &before);
                let hidden = chosen.hidden(doc, (id, &here), key, &before);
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
                let now = held(doc, &here, key, None);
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
                let made = (made.as_ref(), Some(&after[..]));
                let unchanged = match unchanged(doc, made, now.as_ref(), copies)? {
                    Ok(unchanged) => unchanged,
                    Err(open) => return Ok(Err(open)),
                };
                if !found.made && was.as_ref() == made.0 && !unchanged {
                    continue;
                }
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
                        maps.extend(stale.map(|mark| (here.clone(), mark.to_owned(), None, false)));
                    }
                    entries.insert(entry_of(&under(&found.path, key)));
                    let hides = hidden.is_some();
                    maps.push((here.clone(), key.clone(), hidden.or(was), hides));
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
            start: chosen.start.clone().unwrap_or_default(),
            sequences,
            before,
            after,
        }))
    }

    fn write(self, doc: &mut AutoCommit, gone: &Gone) -> Result<Made, Error> {
        let mut copies = Made::default();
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
            let (was, made) = (before.held(id, key), after.held(id, key));
            let (then, since) = ((was.as_ref(), before.heads), (made.as_ref(), after.heads));
            if was == made || !alike(doc, then, since)? {
                continue;
            }
            let now = here.as_ref().and_then(|here| current.held(here, key));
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
