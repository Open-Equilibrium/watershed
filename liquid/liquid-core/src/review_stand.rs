use std::collections::HashMap;

use automerge::{ActorId, AutoCommit, ChangeHash, ObjId, ObjType, Prop, ROOT, ReadDoc, Value};

use crate::ai_mark::beside_cell;
use crate::database::{CELLS, ROWS, shape};
use crate::patch::is_mark_key;
use crate::values::{field_of, ids};
use crate::{BlockId, FieldId, FieldKind};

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

pub(crate) fn entries_at(
    doc: &AutoCommit,
    path: &[String],
    heads: &[ChangeHash],
) -> Vec<(Path, ObjId)> {
    let Some((_, field)) = cell_of(path) else {
        return Vec::new();
    };
    let within = format!("{field}/")..format!("{field}0");
    let cells = value_in(doc, &path[..CELL], Some(heads)).into_iter();
    let items = cells.flat_map(|(_, cells)| doc.map_range_at(cells, within.clone(), heads));
    let entries = items.map(|item| (of_cell(path, &item.key), item.id()));
    entries.collect()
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
    if let Some((_, field)) = cell_of(path)
        && let Ok(shape) = shape(doc, &BlockId::stored(&path[1]), &FieldId::stored(field))
        && shape.kind == FieldKind::Select
        && !shape.several
    {
        let held = |heads: &[ChangeHash]| -> Vec<String> {
            let entries = entries_at(doc, path, heads).into_iter();
            let ids = entries.filter_map(|(path, _)| Some(path[CELL].split_once('/')?.1.into()));
            ids.collect()
        };
        let (own, shown) = (held(&[*one]), shape.cell(held(&[*one, *other])));
        return ids(&shown).iter().any(|id| own.iter().any(|own| own == id));
    }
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
