use std::collections::{HashMap, HashSet};

use automerge::iter::{ListRangeItem, MapRangeItem};
use automerge::transaction::Transactable;
use automerge::{
    AutoCommit, ObjId, ObjType, ReadDoc, ScalarValue, ScalarValueRef, Value, ValueRef,
};

use crate::{Cell, Error, Field, FieldKind, OptionId, RowId};

pub const MAX_VALUES: usize = 50;

#[derive(Clone, Debug)]
pub(crate) struct Shape {
    pub(crate) kind: FieldKind,
    pub(crate) several: bool,
    places: HashMap<String, usize>,
}

impl Shape {
    pub(crate) fn of(field: &Field) -> Self {
        let places = field.options.iter().enumerate();
        Self {
            kind: field.kind,
            several: field.several,
            places: places.map(|(at, o)| (o.id.to_string(), at)).collect(),
        }
    }

    pub(crate) fn holds_values(&self) -> bool {
        holds_values(self.kind)
    }

    pub(crate) fn cell(&self, mut ids: Vec<String>) -> Cell {
        if self.kind == FieldKind::Select {
            ids.retain(|id| self.places.contains_key(id));
            ids.sort_by_key(|id| self.places[id]);
        }
        let mut ids = distinct(ids.iter().map(String::as_str));
        if !self.several {
            ids.truncate(1);
        }
        holding(self.kind, self.several, &ids)
    }
}

pub(crate) fn holds_values(kind: FieldKind) -> bool {
    matches!(kind, FieldKind::Select | FieldKind::Link)
}

pub(crate) fn holding(kind: FieldKind, several: bool, ids: &[impl AsRef<str>]) -> Cell {
    let ids = ids.iter().map(AsRef::as_ref);
    let mut ids = ids.peekable();
    match (kind, ids.peek().copied()) {
        (_, None) => Cell::Empty,
        (FieldKind::Link, _) => Cell::Links(ids.map(RowId::stored).collect()),
        (_, Some(first)) if !several => Cell::Select(OptionId::stored(first)),
        _ => Cell::Options(ids.map(OptionId::stored).collect()),
    }
}

pub(crate) fn ids(cell: &Cell) -> Vec<&str> {
    match cell {
        Cell::Select(option) => vec![option.as_str()],
        Cell::Options(options) => options.iter().map(OptionId::as_str).collect(),
        Cell::Links(rows) => rows.iter().map(RowId::as_str).collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn count(cell: &Cell) -> usize {
    distinct(ids(cell)).len()
}

pub(crate) fn distinct<'a>(ids: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    ids.into_iter().filter(|id| seen.insert(*id)).collect()
}

pub(crate) fn fits(count: usize, held: usize) -> bool {
    count <= held.max(MAX_VALUES)
}

pub(crate) fn changed(
    (kind, several): (FieldKind, bool),
    now: Option<&Cell>,
    add: &Cell,
    remove: &Cell,
) -> Cell {
    let (add, remove) = (ids(add), ids(remove));
    let mut held: Vec<&str> = now.map_or_else(Vec::new, ids);
    held.retain(|id| !remove.contains(id));
    if !several && !add.is_empty() {
        held.clear();
    }
    for id in add {
        if !held.contains(&id) {
            held.push(id);
        }
    }
    holding(kind, several, &held)
}

pub(crate) fn without(cell: &Cell, option: &OptionId) -> Cell {
    match cell {
        Cell::Options(held) if held.contains(option) => {
            let left: Vec<_> = held.iter().filter(|id| *id != option).cloned().collect();
            if left.is_empty() {
                Cell::Empty
            } else {
                Cell::Options(left)
            }
        }
        Cell::Select(held) if held == option => Cell::Empty,
        cell => cell.clone(),
    }
}

pub(crate) fn split_names(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let quoted = rest.strip_prefix('"').and_then(|inner| {
            let mut name = String::new();
            let mut left = inner;
            loop {
                let at = left.find('"')?;
                name.push_str(&left[..at]);
                left = &left[at + 1..];
                match left.strip_prefix('"') {
                    Some(more) => {
                        name.push('"');
                        left = more;
                    }
                    None => break,
                }
            }
            let left = left.trim_start();
            (left.is_empty() || left.starts_with(',')).then_some((name, left))
        });
        let (name, left) = quoted.unwrap_or_else(|| {
            let end = rest.find(',').unwrap_or(rest.len());
            (rest[..end].trim().to_owned(), &rest[end..])
        });
        if !name.is_empty() && seen.insert(name.clone()) {
            names.push(name);
        }
        rest = left.strip_prefix(',').unwrap_or(left).trim_start();
    }
    names
}

pub(crate) fn join_names<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let quoted = |name: &str| {
        if name.contains(',') || name.starts_with('"') || name.trim() != name {
            format!("\"{}\"", name.replace('"', "\"\""))
        } else {
            name.to_owned()
        }
    };
    let names: Vec<String> = names.into_iter().map(quoted).collect();
    names.join(", ")
}

pub(crate) struct Held {
    field: String,
    ids: Vec<(i64, String)>,
}

fn text(value: &Value<'_>) -> Option<String> {
    match value {
        Value::Scalar(value) => match value.as_ref() {
            ScalarValue::Str(text) => Some(text.to_string()),
            _ => None,
        },
        Value::Object(_) => None,
    }
}

fn rank_of(value: &ScalarValueRef<'_>) -> i64 {
    match value {
        ScalarValueRef::Int(rank) => *rank,
        ScalarValueRef::Uint(rank) => *rank as i64,
        _ => 0,
    }
}

fn listed(doc: &AutoCommit, list: &ObjId) -> Vec<(i64, String)> {
    let items = doc.list_range(list, ..).enumerate();
    items
        .filter_map(|(at, item)| Some((at as i64, text(&item.value.into_value())?)))
        .collect()
}

pub(crate) fn field_of(key: &str) -> &str {
    key.split_once('/').map_or(key, |(field, _)| field)
}

fn held_of<'a>(held: &'a mut Vec<Held>, field: &str) -> &'a mut Vec<(i64, String)> {
    let at = held.iter().position(|held| held.field == field);
    let at = at.unwrap_or_else(|| {
        held.push(Held {
            field: field.to_owned(),
            ids: Vec::new(),
        });
        held.len() - 1
    });
    &mut held[at].ids
}

pub(crate) fn add(held: &mut Vec<Held>, field: &str, item: &ListRangeItem<'_>) {
    if let ValueRef::Scalar(ScalarValueRef::Str(id)) = &item.value {
        held_of(held, field).push((item.index as i64, id.to_string()));
    }
}

pub(crate) fn hold(doc: &AutoCommit, cells: &ObjId, item: &MapRangeItem<'_>, held: &mut Vec<Held>) {
    if let Some((field, id)) = item.key.split_once('/') {
        if let ValueRef::Scalar(rank) = &item.value {
            held_of(held, field).push((rank_of(rank), id.to_owned()));
        }
        return;
    }
    let found = held_of(held, &item.key);
    match &item.value {
        ValueRef::Object(ObjType::List) => found.extend(listed(doc, &item.id())),
        _ if item.conflict => {
            let all = doc.get_all(cells, &*item.key).unwrap_or_default();
            found.extend(all.iter().filter_map(|(value, _)| Some((0, text(value)?))));
        }
        ValueRef::Scalar(ScalarValueRef::Str(id)) => found.push((0, id.to_string())),
        _ => {}
    }
}

impl Held {
    pub(crate) fn field(&self) -> &str {
        &self.field
    }

    pub(crate) fn cell(mut self, shape: &Shape) -> Cell {
        self.ids.sort();
        shape.cell(self.ids.into_iter().map(|(_, id)| id).collect())
    }
}

fn keyed(doc: &AutoCommit, cells: &ObjId, field: &str) -> Vec<(i64, String)> {
    let keys = doc.map_range(cells, format!("{field}/")..format!("{field}0"));
    keys.filter_map(|item| {
        let id = item.key.split_once('/')?.1.to_owned();
        let rank = match &item.value {
            ValueRef::Scalar(rank) => rank_of(rank),
            ValueRef::Object(_) => 0,
        };
        Some((rank, id))
    })
    .collect()
}

pub(crate) fn found(doc: &AutoCommit, cells: &ObjId, field: &str) -> (bool, bool) {
    let (mut keyed, mut several) = (false, false);
    for item in doc.map_range(cells, field.to_owned()..format!("{field}0")) {
        match item.key == field {
            true => several = item.conflict,
            false => keyed |= item.key.contains('/'),
        }
    }
    (keyed, several)
}

pub(crate) fn stored(
    doc: &AutoCommit,
    cells: &ObjId,
    field: &str,
) -> Result<Vec<(i64, String)>, Error> {
    let mut found = keyed(doc, cells, field);
    match doc.get(cells, field)? {
        Some((Value::Object(ObjType::List), list)) => found.extend(listed(doc, &list)),
        Some(_) => {
            let all = doc.get_all(cells, field)?;
            found.extend(all.iter().filter_map(|(value, _)| Some((0, text(value)?))));
        }
        None => {}
    }
    found.sort();
    let mut seen = HashSet::new();
    found.retain(|(_, id)| seen.insert(id.clone()));
    Ok(found)
}

pub(crate) fn clear(doc: &mut AutoCommit, cells: &ObjId, field: &str) -> Result<(), Error> {
    for (_, id) in keyed(doc, cells, field) {
        doc.delete(cells, format!("{field}/{id}"))?;
    }
    Ok(())
}

pub(crate) fn put_again(
    doc: &mut AutoCommit,
    cells: &ObjId,
    field: &str,
    added: &Cell,
) -> Result<(), Error> {
    let stored = stored(doc, cells, field)?;
    let linked = matches!(added, Cell::Links(_));
    for id in ids(added) {
        let known = stored.iter().find(|(_, known)| known == id);
        let rank = known.map_or(0, |(rank, _)| *rank);
        let key = format!("{field}/{id}");
        let held = doc.get(cells, &key)?;
        let another = match held.as_ref().map(|(held, _)| held.as_scalar()) {
            Some(Some(ScalarValue::Int(_))) => ScalarValue::Uint(rank as u64),
            None if !linked => ScalarValue::Boolean(true),
            _ => ScalarValue::Int(rank),
        };
        doc.put(cells, key, another)?;
    }
    Ok(())
}

fn take_out(
    doc: &mut AutoCommit,
    cells: &ObjId,
    field: &str,
    stays: impl Fn(&str) -> bool,
) -> Result<(), Error> {
    for (_, id) in keyed(doc, cells, field) {
        if !stays(&id) {
            doc.delete(cells, format!("{field}/{id}"))?;
        }
    }
    match doc.get(cells, field)? {
        Some((Value::Object(ObjType::List), list)) => {
            for (at, id) in listed(doc, &list).into_iter().rev() {
                if !stays(&id) {
                    doc.delete(&list, at as usize)?;
                }
            }
        }
        Some(_) => {
            let all = doc.get_all(cells, field)?;
            let old: Vec<Option<String>> = all.iter().map(|(value, _)| text(value)).collect();
            if !old.iter().all(|id| id.as_deref().is_some_and(&stays)) {
                doc.delete(cells, field)?;
                for id in old.iter().flatten().filter(|id| stays(id)) {
                    doc.put(cells, format!("{field}/{id}"), true)?;
                }
            }
        }
        None => {}
    }
    Ok(())
}

pub(crate) fn put(
    doc: &mut AutoCommit,
    cells: &ObjId,
    field: &str,
    value: &Cell,
    unseen: &[String],
) -> Result<(), Error> {
    let wanted = ids(value);
    let hidden = |id: &str| unseen.iter().any(|known| known == id);
    take_out(doc, cells, field, |id| wanted.contains(&id) || hidden(id))?;
    let linked = matches!(value, Cell::Links(_));
    let left = stored(doc, cells, field)?;
    let (mut kept, others): (Vec<&str>, Vec<&str>) = left
        .iter()
        .map(|(_, id)| id.as_str())
        .partition(|id| wanted.contains(id));
    let mut next = left.last().map_or(0, |(rank, _)| rank + 1);
    let mut order = wanted;
    if linked && !order.starts_with(&kept) {
        if doc.get(cells, field)?.is_some() {
            doc.delete(cells, field)?;
        }
        order.extend(others);
        (kept, next) = (Vec::new(), 0);
    }
    for id in order.iter().filter(|id| !kept.contains(id)) {
        let rank = if linked {
            ScalarValue::Int(next)
        } else {
            ScalarValue::Boolean(true)
        };
        doc.put(cells, format!("{field}/{id}"), rank)?;
        next += 1;
    }
    Ok(())
}
