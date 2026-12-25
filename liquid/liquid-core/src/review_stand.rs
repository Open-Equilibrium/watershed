use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use automerge::{
    ActorId, AutoCommit, ChangeHash, ObjId, ObjType, Prop, ROOT, ReadDoc, ScalarValue, Value,
};

use crate::ai_mark::beside_cell;
use crate::database::{CELLS, FIELDS, ROWS, SEVERAL};
use crate::model::{self, ATTACHMENT, BLOCKS, DELETED, KIND};
use crate::patch::is_mark_key;
use crate::revision_changes::object;
use crate::values::field_of;

pub(crate) type Path = Vec<String>;

pub(crate) const CELL: usize = 5;

pub(crate) type Found = (Value<'static>, ObjId);
pub(crate) type Heads<'a> = Option<&'a [ChangeHash]>;

pub(crate) fn cell_of(path: &[String]) -> Option<(&str, &str)> {
    match path {
        [_, _, rows, row, cells, key, ..] if rows == ROWS && cells == CELLS => {
            Some((row, field_of(key)))
        }
        _ => None,
    }
}

pub(crate) fn is_aside(key: &str) -> bool {
    is_mark_key(key) || beside_cell(key).is_some()
}

pub(crate) fn of_cell(path: &[String], field: &str) -> Path {
    [&path[..CELL], &[field.to_owned()]].concat()
}

pub(crate) fn read(
    doc: &AutoCommit,
    map: &ObjId,
    key: impl Into<Prop>,
    heads: Heads,
) -> Option<Found> {
    let found = match heads {
        Some(heads) => doc.get_at(map, key, heads),
        None => doc.get(map, key),
    };
    let (value, id) = found.ok()??;
    Some((value.into_owned(), id))
}

pub(crate) fn value_in(doc: &AutoCommit, path: &[String], heads: Heads) -> Option<Found> {
    let mut found = (Value::Object(ObjType::Map), ROOT);
    for key in path {
        match found.0 {
            Value::Object(ObjType::Map | ObjType::Table) => {}
            _ => break,
        }
        found = read(doc, &found.1, key.as_str(), heads)?;
    }
    Some(found)
}

pub(crate) fn deletions(doc: &AutoCommit, path: &[String], heads: Heads) -> Vec<(Path, ObjId)> {
    let entries = (1..=path.len()).filter_map(|end| {
        let (_, entry) =
            value_in(doc, &path[..end], heads).filter(|(value, _)| value.is_object())?;
        let (deleted, by) = read(doc, &entry, DELETED, heads)?;
        let of = [&path[..end], &[DELETED.to_owned()]].concat();
        (deleted.as_bool() == Some(true)).then_some((of, by))
    });
    entries.collect()
}

pub(crate) fn rewritten_fields(paths: &[Path]) -> HashSet<&[String]> {
    let whole: HashSet<&[String]> = paths.iter().map(Vec::as_slice).collect();
    let fields = paths.iter().filter_map(|path| match path.as_slice() {
        [blocks, _, fields, _, key]
            if blocks == BLOCKS && fields == FIELDS && (key == KIND || key == SEVERAL) =>
        {
            Some(&path[..4])
        }
        _ => None,
    });
    fields.filter(|field| !whole.contains(field)).collect()
}

pub(crate) struct Order {
    places: HashMap<ChangeHash, usize>,
    by: Vec<(usize, u64)>,
    clocks: Option<Vec<Vec<u64>>>,
}

impl Order {
    pub(crate) fn of(doc: &mut AutoCommit, from: &[ChangeHash]) -> Self {
        let changes = doc.get_changes_meta(from);
        let mut actors: HashMap<&ActorId, usize> = HashMap::new();
        let mut places = HashMap::new();
        let mut by = Vec::new();
        for change in &changes {
            let next = actors.len();
            let actor = *actors.entry(&*change.actor).or_insert(next);
            places.insert(change.hash, by.len());
            by.push((actor, change.seq));
        }
        let mut pairs = changes.windows(2);
        if pairs.all(|pair| pair[1].deps == [pair[0].hash]) {
            return Self {
                places,
                by,
                clocks: None,
            };
        }
        let mut clocks: Vec<Vec<u64>> = Vec::with_capacity(changes.len());
        for (change, (actor, seq)) in changes.iter().zip(&by) {
            let mut clock = vec![0; actors.len()];
            for dep in change.deps.iter().filter_map(|dep| places.get(dep)) {
                let seen = clock.iter_mut().zip(&clocks[*dep]);
                seen.for_each(|(mine, other)| *mine = (*mine).max(*other));
            }
            clock[*actor] = *seq;
            clocks.push(clock);
        }
        Self {
            places,
            by,
            clocks: Some(clocks),
        }
    }

    pub(crate) fn saw(&self, later: &ChangeHash, earlier: &ChangeHash) -> bool {
        let (Some(&later), Some(&earlier)) = (self.places.get(later), self.places.get(earlier))
        else {
            return false;
        };
        match &self.clocks {
            None => earlier < later,
            Some(clocks) => {
                let (actor, seq) = self.by[earlier];
                earlier != later && clocks[later][actor] >= seq
            }
        }
    }
}

pub(crate) fn is_later(one: &ObjId, other: &ObjId) -> bool {
    match (one, other) {
        (ObjId::Id(one, by, _), ObjId::Id(other, with, _)) => (one, by) > (other, with),
        _ => false,
    }
}

pub(crate) fn is_shown_over(
    doc: &mut AutoCommit,
    path: &[String],
    one: &ChangeHash,
    other: &ChangeHash,
) -> bool {
    let last = doc.get_change_meta_by_hash(one).map(|by| by.max_op);
    let first = doc.get_change_meta_by_hash(other).map(|by| by.start_op);
    if first.is_none() || first > last {
        return false;
    }
    let wrote = |hash: &ChangeHash| {
        value_in(doc, path, Some(&[*hash])).filter(|(value, _)| !value.is_object())
    };
    match (wrote(one), wrote(other)) {
        (Some((_, one)), Some((_, other))) => is_later(&one, &other),
        _ => false,
    }
}

fn is_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn ids_of(doc: &AutoCommit, (value, id): &Found, heads: Heads) -> Vec<String> {
    match value {
        Value::Scalar(value) => match value.as_ref() {
            ScalarValue::Str(text) if is_id(text) => vec![text.to_string()],
            _ => Vec::new(),
        },
        Value::Object(ObjType::List) => {
            let count = heads.map_or_else(|| doc.length(id), |heads| doc.length_at(id, heads));
            let items = (0..count).filter_map(|at| read(doc, id, at, heads));
            let told = items.filter_map(|(value, item)| match value {
                Value::Object(_) => read(doc, &item, ATTACHMENT, heads)?.0.into_string().ok(),
                value => value.into_string().ok(),
            });
            told.collect()
        }
        Value::Object(_) => Vec::new(),
    }
}

fn held_ids(doc: &AutoCommit, cells: &[String], field: &str, heads: Heads) -> Vec<String> {
    let Some((_, cells)) = value_in(doc, cells, heads) else {
        return Vec::new();
    };
    let within = format!("{field}/")..format!("{field}0");
    let mut found: Vec<String> = match heads {
        Some(heads) => doc
            .map_range_at(&cells, within, heads)
            .filter_map(|item| Some(item.key.split_once('/')?.1.to_owned()))
            .collect(),
        None => doc
            .map_range(&cells, within)
            .filter_map(|item| Some(item.key.split_once('/')?.1.to_owned()))
            .collect(),
    };
    let one = read(doc, &cells, field, heads);
    found.extend(one.iter().flat_map(|one| ids_of(doc, one, heads)));
    found
}

fn items(value: &Value) -> Vec<String> {
    match serde_json::from_str(value.as_str().unwrap_or_default()) {
        Ok(serde_json::Value::Array(items)) => items.iter().map(ToString::to_string).collect(),
        Ok(serde_json::Value::Object(items)) => {
            let items = items.iter();
            items.map(|(key, value)| format!("{key} {value}")).collect()
        }
        _ => Vec::new(),
    }
}

fn before(doc: &mut AutoCommit, hash: &ChangeHash) -> Vec<ChangeHash> {
    let change = doc.get_change_meta_by_hash(hash);
    change
        .map(|change| change.deps.to_vec())
        .unwrap_or_default()
}

type CellKey<'a> = (&'a [String], &'a str);

#[derive(Default)]
pub(crate) struct Standing<'a> {
    oldest: Option<(usize, &'a ChangeHash)>,
    order: OnceCell<Order>,
    cells: HashMap<CellKey<'a>, Vec<(&'a str, &'a ChangeHash)>>,
    kinds: HashMap<&'a [String], Vec<&'a ChangeHash>>,
    others: HashMap<&'a [String], Vec<&'a ChangeHash>>,
    reverted: HashSet<&'a ChangeHash>,
}

impl<'a> Standing<'a> {
    pub(crate) fn add(&mut self, ago: usize, hash: &'a ChangeHash, paths: &'a [Path]) {
        if self.oldest.is_none_or(|(oldest, _)| oldest < ago) {
            self.oldest = Some((ago, hash));
        }
        let rewritten = rewritten_fields(paths);
        for field in &rewritten {
            self.kinds.entry(field).or_default().push(hash);
        }
        for path in paths {
            let Some((_, field)) = cell_of(path) else {
                self.others.entry(path).or_default().push(hash);
                continue;
            };
            let of = [BLOCKS, &path[1], FIELDS, field].map(str::to_owned);
            if !rewritten.contains(&of[..]) {
                let known = self.cells.entry((&path[..CELL], field)).or_default();
                known.push((&path[CELL], hash));
            }
        }
    }

    pub(crate) fn revert(&mut self, hash: &'a ChangeHash) {
        self.reverted.insert(hash);
    }

    pub(crate) fn is_gone(&self, doc: &AutoCommit, path: &[String]) -> bool {
        deletions(doc, path, None).into_iter().any(|(of, by)| {
            let writes = self.others.get(&of[..]).into_iter().flatten();
            let mut reverted = writes.filter(|by| self.reverted.contains(**by));
            !reverted
                .any(|hash| value_in(doc, &of, Some(&[**hash])).is_some_and(|(_, id)| id == by))
        })
    }

    fn saw(&self, doc: &mut AutoCommit, later: &ChangeHash, earlier: &ChangeHash) -> bool {
        let order = self.order.get_or_init(|| {
            let from = self.oldest.map(|(_, oldest)| before(doc, oldest));
            Order::of(doc, &from.unwrap_or_default())
        });
        order.saw(later, earlier)
    }

    pub(crate) fn cell(
        &self,
        doc: &mut AutoCommit,
        path: &[String],
        hash: &ChangeHash,
    ) -> Option<Vec<String>> {
        let (row, field) = cell_of(path)?;
        let (path, cells) = (&path[..=CELL], &path[..CELL]);
        let wrote = value_in(doc, path, Some(&[*hash]))?;
        let of = [BLOCKS, &path[1], FIELDS, field];
        object(doc, &of)?;
        let row = object(doc, &[BLOCKS, &path[1], ROWS, row])?;
        let ids = match path[CELL].split_once('/') {
            Some((_, id)) => vec![id.to_owned()],
            None => ids_of(doc, &wrote, Some(&[*hash])),
        };
        let now = held_ids(doc, cells, field, None);
        let kept: Vec<String> = ids.iter().filter(|id| now.contains(id)).cloned().collect();
        if !kept.is_empty() {
            return Some(kept);
        }
        let of = of.map(str::to_owned);
        let mut kinds = self.kinds.get(&of[..]).into_iter().flatten();
        if !ids.is_empty() && !kinds.any(|kind| !self.saw(doc, hash, kind)) {
            return None;
        }
        let writes = self.cells.get(&(cells, field)).into_iter().flatten();
        for (key, by) in writes.filter(|(_, by)| *by != hash) {
            let replaced = if ids.is_empty() && *key == field {
                let by = value_in(doc, path, Some(&[**by]));
                by.is_some_and(|(_, by)| is_later(&by, &wrote.1))
            } else if self.saw(doc, by, hash) {
                let then = held_ids(doc, cells, field, Some(&[**by]));
                let taken = match ids.is_empty() {
                    true => {
                        let before = before(doc, by);
                        held_ids(doc, cells, field, Some(&before))
                    }
                    false => ids.clone(),
                };
                !taken.is_empty() && !then.iter().any(|id| taken.contains(id))
            } else {
                false
            };
            if replaced {
                return None;
            }
        }
        let cells = model::child(doc, &row, CELLS)?;
        let held = doc.keys(&cells).any(|key| field_of(&key) == field);
        held.then(Vec::new)
    }

    pub(crate) fn other(&self, doc: &mut AutoCommit, path: &[String], hash: &ChangeHash) -> bool {
        if path.last().is_some_and(|key| key == DELETED) || self.is_gone(doc, path) {
            return false;
        }
        let wrote = value_in(doc, path, Some(&[*hash]));
        let (Some((wrote, own)), Some((now, _))) = (wrote, value_in(doc, path, None)) else {
            return false;
        };
        if let (Value::Object(wrote), Value::Object(now)) = (&wrote, &now) {
            return wrote == now;
        }
        let writes = self.others.get(path).into_iter().flatten();
        let mut writes = writes.filter(|by| **by != hash);
        let replaced = writes.any(|by| {
            let by = value_in(doc, path, Some(&[**by]));
            by.is_some_and(|(_, by)| is_later(&by, &own))
        });
        if !replaced {
            return true;
        }
        let before = before(doc, hash);
        let before = value_in(doc, path, Some(&before));
        let before = before.map(|(before, _)| items(&before));
        let (before, now) = (before.unwrap_or_default(), items(&now));
        let mut added = items(&wrote).into_iter();
        added.any(|item| !before.contains(&item) && now.contains(&item))
    }
}
