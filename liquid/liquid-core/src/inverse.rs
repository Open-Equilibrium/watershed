use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::RangeInclusive;

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::Transactable;
use automerge::{ActorId, AutoCommit, Change, ChangeHash, ObjId, Prop, ROOT, ReadDoc};

use crate::copies::{Copies, Heads, Held, Made, Open, Units, alike, fields, pair_copies, places};
use crate::inverse_sequence::{Aligned, Rewrite, put};
use crate::patch::{self, object};
use crate::review_stand::{Order, is_later};
use crate::{BlockId, CopiedRun, Document, Error, FieldId, database, model, section_value, values};
use crate::{app_draft, entry_map, root_map};

pub(crate) const MARK: &str = "ai.";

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
    Some(held_as(value, id))
}

struct Chosen<'a> {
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

    fn before(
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
    let mut changes = changes.to_vec();
    changes.sort_by(|one, other| {
        let of = |change: &Change| (change.start_op(), change.actor_id().clone());
        of(one).cmp(&of(other))
    });
    let chosen = Chosen::of(&changes, Some(start.clone()));
    let runs = runs(doc, &changes);
    for run in runs.iter().rev() {
        let heads = (run.before.clone(), run.after.clone());
        let inverse = if taken.copied.is_empty() {
            Inverse::of(doc, (&chosen, run.changes), heads, copies, &mut left)?
        } else {
            let mut copies = copies.clone();
            taken.copied.iter().for_each(|run| copies.follow_newer(run));
            Inverse::of(doc, (&chosen, run.changes), heads, &copies, &mut left)?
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
    let chosen = Chosen::of(&since, None);
    let changes = (&chosen, &since[..]);
    let inverse = Inverse::of(doc, changes, heads, &Copies::none(), &mut Left::new())?;
    let made = inverse.map(|inverse| inverse.write(doc)).ok().transpose()?;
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
    (chosen, touched): (&Chosen, &BTreeMap<ObjId, Touched>),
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
                chosen.before(doc, id, key, before),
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
                let cell = |key: &String| match heads {
                    Some(heads) if heads == before => {
                        chosen.before(doc, cells.as_ref()?, key, heads)
                    }
                    heads => held(doc, cells.as_ref()?, key, heads),
                };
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

fn stays(map: &ObjId, key: &str) -> bool {
    if *map == ROOT {
        root_map::is_name(key)
    } else {
        entry_map::NAMES.contains(&key)
    }
}

struct Inverse {
    entries: BTreeSet<Vec<String>>,
    maps: Vec<(ObjId, String, Option<Held>, bool)>,
    start: Vec<ChangeHash>,
    sequences: Vec<(ObjId, Rewrite)>,
    before: Vec<ChangeHash>,
}

impl Inverse {
    fn of(
        doc: &AutoCommit,
        (chosen, changes): (&Chosen, &[Change]),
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
        let idle = idle(doc, (chosen, &touched), (&before, &after), &aligned)?;
        let heads = (&before[..], &after[..]);
        if let Err(open) = changed_since(doc, (chosen, &touched), heads, copies, left)? {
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
                let was = chosen.before(doc, id, key, &before);
                let hidden = chosen.hidden(doc, (id, &here), key, &before);
                if !found.made && was == made && hidden.is_none() {
                    continue;
                }
                let now = held(doc, &here, key, None);
                let made = (made.as_ref(), &after[..]);
                let unchanged = match unchanged(doc, made, now.as_ref(), copies)? {
                    Ok(unchanged) => unchanged,
                    Err(open) => return Ok(Err(open)),
                };
                if !found.made && was.as_ref() == made.0 && !unchanged {
                    continue;
                }
                let newer_draft = is_draft(&found.path, key) && app_draft::begun_since(doc, &after);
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
                    entries.insert(entry_of(&under(&found.path, key)));
                    let hides = hidden.is_some();
                    maps.push((here.clone(), key.clone(), hidden.or(was), hides));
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
            start: chosen.start.clone().unwrap_or_default(),
            sequences,
            before,
        }))
    }

    fn write(self, doc: &mut AutoCommit) -> Result<Made, Error> {
        let mut copies = Made::default();
        for (map, key, value, hidden) in self.maps {
            let then = if hidden { &self.start } else { &self.before };
            let shared = by_key(doc, &map, &key, None).filter(|_| stays(&map, &key));
            match value {
                Some(Held::Object(_, from)) if let Some(shared) = shared => {
                    refill(doc, &shared, from, then, &mut copies)?;
                }
                Some(value) => put(doc, &map, &key, value, then, &mut copies)?,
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
    (chosen, touched): (&Chosen, &BTreeMap<ObjId, Touched>),
    (before, after): (&[ChangeHash], &[ChangeHash]),
    aligned: &HashMap<&ObjId, Aligned>,
) -> Result<Vec<Vec<Step>>, Error> {
    let mut idle = Vec::new();
    for (id, found) in touched.iter().filter(|(_, found)| !found.made) {
        let here = walk(doc, &found.path, None, aligned);
        for key in &found.keys {
            let (was, made) = (
                chosen.before(doc, id, key, before),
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
