use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use automerge::iter::{DocItem, DocObjItem, MapRangeItem};
use automerge::transaction::Transactable;
use automerge::{
    AutoCommit, ChangeHash, ObjId, ObjType, ROOT, ReadDoc, ScalarValue, ScalarValueRef, Value,
    ValueRef,
};
use serde::{Deserialize, Serialize};

use crate::model::{self, BLOCKS, KIND, NAME, SORT, Siblings, WRITTEN};
use crate::numbering::{self, GIVEN, NUMBER, PREFIX};
use crate::row_move::{self, Kept, RowAt};
use crate::shown_id::{self, MAX_NUMBER, NumberedId};
use crate::sort_key::{Gone, Ordered, Spot, order};
use crate::template::{self, Names};
use crate::values::{self, Held, Shape};
use crate::{BlockId, Cell, Error, FieldId, FieldKind, OptionId, Place, RowId};

const DATABASE: &str = "database";
pub(crate) const FIELDS: &str = "fields";
pub(crate) const ROWS: &str = "rows";
pub(crate) const CELLS: &str = "cells";
pub(crate) const OPTIONS: &str = "options";
const COLOR: &str = "color";
const FORMULA: &str = "formula";
const FORMAT: &str = "format";
const LINK: &str = "link";
const SEVERAL: &str = "several";
const FROM_APP: &str = "from_app";
const FOUND: &str = "found";

pub use liquid_channel::MAX_FIELDS;
pub const MAX_OPTIONS: usize = 500;
pub const MAX_DECIMALS: u8 = 8;

pub const MAX_FILES: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Database {
    pub name: String,
    pub fields: Vec<Field>,
}

impl Field {
    pub(crate) fn number_of(&self, id: &str) -> Option<u64> {
        self.numbers_of(id).first().copied()
    }

    fn numbers_of(&self, id: &str) -> Vec<u64> {
        let own: Vec<&str> = std::iter::once(&self.prefix)
            .chain(&self.former)
            .map(String::as_str)
            .collect();
        shown_id::numbers_in(&own, id)
    }

    pub(crate) fn brought_id(&self, id: &str) -> Option<String> {
        let mut readings = shown_id::readings(id).into_iter();
        let (prefix, number) = readings.find(|(prefix, _)| self.brought.contains(prefix))?;
        Some(shown_id::written(&prefix, number))
    }

    pub(crate) fn typed_id(&self, id: &str) -> Option<Cell> {
        if self.prefix.is_empty() && !shown_id::readings(id).is_empty() {
            return Some(Cell::Text(id.trim().to_owned()));
        }
        if let Some(brought) = self.brought_id(id) {
            return Some(Cell::Text(brought));
        }
        Some(Cell::Number(self.typed_number(id)? as f64))
    }

    pub(crate) fn typed_number(&self, id: &str) -> Option<u64> {
        shown_id::number(id.trim()).or_else(|| self.number_of(id))
    }
}

impl Database {
    pub(crate) fn field(&self, field: &FieldId) -> Result<&Field, Error> {
        self.fields
            .iter()
            .find(|known| known.id == *field)
            .ok_or(Error::NotFound)
    }

    pub(crate) fn title_at(&self) -> Option<usize> {
        self.fields
            .iter()
            .position(|field| field.kind != FieldKind::Id)
    }

    pub fn title(&self) -> Option<&Field> {
        self.title_at().map(|at| &self.fields[at])
    }

    pub(crate) fn numbers_of(&self, id: &str) -> HashSet<u64> {
        let ids = self
            .fields
            .iter()
            .filter(|field| field.kind == FieldKind::Id);
        ids.flat_map(|field| field.numbers_of(id)).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub id: FieldId,
    pub name: String,
    pub kind: FieldKind,
    pub options: Vec<SelectOption>,
    pub formula: String,
    pub format: NumberFormat,
    pub link: Option<BlockId>,
    pub prefix: String,
    pub former: Vec<String>,
    pub(crate) brought: Vec<String>,
    pub several: bool,
    pub found: bool,
}

impl Field {
    pub(crate) fn names_of<'a>(&'a self, options: &[OptionId]) -> impl Iterator<Item = &'a str> {
        let found = options
            .iter()
            .filter_map(|id| self.options.iter().find(|known| known.id == *id));
        found.map(|option| option.name.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NumberFormat {
    pub style: NumberStyle,
    pub decimals: Option<u8>,
    pub thousands: bool,
}

impl Default for NumberFormat {
    fn default() -> Self {
        Self {
            style: NumberStyle::Plain,
            decimals: None,
            thousands: true,
        }
    }
}

impl NumberFormat {
    fn shown(&self) -> Vec<String> {
        let mut shown = Vec::new();
        match &self.style {
            NumberStyle::Plain => {}
            NumberStyle::Percent => shown.push("Percent".into()),
            NumberStyle::Currency(code) => shown.push(code.clone()),
        }
        match self.decimals {
            None => {}
            Some(1) => shown.push("1 decimal".into()),
            Some(decimals) => shown.push(format!("{decimals} decimals")),
        }
        if !self.thousands {
            shown.push("no thousands separator".into());
        }
        shown
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumberStyle {
    #[default]
    Plain,
    Percent,
    Currency(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectOption {
    pub id: OptionId,
    pub name: String,
    pub color: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: RowId,
    pub cells: Vec<(FieldId, Cell)>,
    pub computed: Vec<(FieldId, crate::Value)>,
    pub links: Vec<(FieldId, Vec<LinkedRow>)>,
    pub page: bool,
    pub(crate) kept_page: Option<crate::PageId>,
    pub comments: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedRow {
    pub table: BlockId,
    pub id: RowId,
    pub name: String,
    pub shown_id: Option<String>,
    pub page: bool,
    pub moved: Option<BlockId>,
}

pub(crate) fn joined(linked: &[LinkedRow]) -> String {
    let names: Vec<&str> = linked.iter().map(|row| row.name.as_str()).collect();
    names.join(", ")
}

impl Row {
    pub fn cell(&self, field: &FieldId) -> Option<&Cell> {
        self.cells
            .iter()
            .find(|(id, _)| id == field)
            .map(|(_, cell)| cell)
    }

    pub(crate) fn computed(&self, field: &FieldId) -> Option<&crate::Value> {
        self.computed
            .iter()
            .find(|(id, _)| id == field)
            .map(|(_, value)| value)
    }

    pub(crate) fn number(&self, field: &FieldId) -> Option<f64> {
        number(self.cell(field), self.computed(field))
    }
}

pub(crate) fn number(cell: Option<&Cell>, computed: Option<&crate::Value>) -> Option<f64> {
    match (cell, computed) {
        (Some(Cell::Number(number)), _) | (None, Some(crate::Value::Number(number))) => {
            Some(*number)
        }
        _ => None,
    }
}

pub(crate) struct Index {
    pub(crate) rows: Vec<Indexed>,
    pub(crate) positions: HashMap<RowId, usize>,
    pub(crate) stamp: u64,
    pub(crate) links: u64,
    pub(crate) members: u64,
    pub(crate) unlinked: HashMap<FieldId, Unlinked>,
    ids: Vec<(FieldId, String)>,
    unnumbered: bool,
    pub(crate) gone: Vec<Gone>,
    pub(crate) moved: HashMap<RowId, RowAt>,
    pub(crate) away: HashMap<FieldId, Away>,
}

pub(crate) struct Away {
    pub(crate) read: (u64, u64),
    pub(crate) linked: Arc<BTreeMap<BlockId, Vec<(RowId, RowId)>>>,
    pub(crate) rows: HashMap<RowId, usize>,
}

pub(crate) struct Unlinked {
    pub(crate) read: (u64, Option<u64>),
    pub(crate) away: Option<HashMap<RowId, usize>>,
    pub(crate) rows: Arc<HashSet<RowId>>,
}

pub(crate) fn stamp() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(crate) struct Indexed {
    pub(crate) sort: String,
    pub(crate) id: RowId,
    pub(crate) cells: HashMap<String, Cell>,
    pub(crate) written: bool,
    pub(crate) number: Option<u64>,
    pub(crate) kept: Option<Box<Kept>>,
}

impl Ordered for Indexed {
    fn spot(&self) -> Spot<'_> {
        (Some(&self.sort), self.id.as_str())
    }
}

impl Index {
    pub(crate) fn read(doc: &AutoCommit, block: &BlockId) -> Result<Self, Error> {
        let entry = entry(doc, block)?;
        let shapes = shapes(doc, &map(doc, &entry, FIELDS)?);
        let rows_map = map(doc, &entry, ROWS)?;
        let number_key = numbering::number_key(doc, &entry);
        let (rows, gone) = Walk::rows(doc, &rows_map, &shapes, &number_key);
        let mut index = Self {
            rows,
            gone,
            positions: HashMap::new(),
            stamp: stamp(),
            links: stamp(),
            members: stamp(),
            unlinked: HashMap::new(),
            ids: Vec::new(),
            unnumbered: false,
            moved: row_move::all_moved(doc, block).into_iter().collect(),
            away: HashMap::new(),
        };
        index.reposition(0);
        index.show_ids(doc, block)?;
        Ok(index)
    }

    pub(crate) fn reread(
        &mut self,
        doc: &AutoCommit,
        block: &BlockId,
        rows: &[RowId],
    ) -> Result<(), Error> {
        let entry = entry(doc, block)?;
        let shapes = shapes(doc, &map(doc, &entry, FIELDS)?);
        let rows_map = map(doc, &entry, ROWS)?;
        let number_key = numbering::number_key(doc, &entry);
        let mut renumbered = false;
        let mut placed: HashMap<&RowId, Indexed> = HashMap::new();
        let mut from = self.rows.len();
        let beside = rows.iter().filter(|row| !self.positions.contains_key(row));
        let beside: HashSet<&str> = beside.map(RowId::as_str).collect();
        if !beside.is_empty() {
            self.gone.retain(|(_, row)| !beside.contains(row.as_str()));
        }
        let kept = self.gone.len();
        for row in rows {
            match row_move::moved(doc, block, row) {
                Some(moved) => self.moved.insert(row.clone(), moved.to),
                None => self.moved.remove(row),
            };
            let known = self.positions.get(row).map(|&at| &self.rows[at]);
            let shared = known.is_some_and(Indexed::shares_id);
            let stored = model::stored_in(doc, &rows_map, row.as_str());
            let read = stored.as_ref().filter(|row| row.is_live()).map(|stored| {
                let mut read = Indexed::read(doc, &rows_map, stored, &shapes, &number_key);
                read.show_ids(&self.ids, shared);
                read
            });
            if read.is_none() {
                self.gone.extend(stored.and_then(|row| row.gone()));
            }
            renumbered |= known.map(|row| row.number) != read.as_ref().map(|row| row.number);
            match (self.positions.get(row), read) {
                (Some(&at), Some(read)) if self.rows[at].sort == read.sort => self.rows[at] = read,
                (_, read) => {
                    if let Some(at) = self.positions.remove(row) {
                        from = from.min(at);
                    }
                    if let Some(read) = read {
                        placed.insert(row, read);
                    }
                }
            }
        }
        if self.gone.len() > kept {
            self.gone.sort_by(order);
            self.gone.dedup();
        }
        self.rows
            .extract_if(from.., |row| !self.positions.contains_key(&row.id))
            .for_each(drop);
        for row in placed.values() {
            from = from.min(self.spot(row));
        }
        if !placed.is_empty() {
            self.rows.extend(placed.into_values());
            self.rows[from..].sort_by(order);
        }
        self.reposition(from);
        self.links = self.stamp;
        self.members = self.stamp;
        if renumbered {
            self.fill_ids();
        }
        Ok(())
    }

    pub(crate) fn show_ids(&mut self, doc: &AutoCommit, block: &BlockId) -> Result<(), Error> {
        self.ids = numbering::prefixes(doc, block)?;
        self.fill_ids();
        Ok(())
    }

    fn fill_ids(&mut self) {
        self.stamp = stamp();
        self.unnumbered = self.rows.iter().any(Indexed::awaits_number);
        if self.ids.is_empty() {
            return;
        }
        let mut seen = HashSet::new();
        let shared: HashSet<u64> = self
            .rows
            .iter()
            .filter_map(|row| row.number)
            .filter(|number| !seen.insert(*number))
            .collect();
        for row in &mut self.rows {
            let shared = row.number.is_some_and(|number| shared.contains(&number));
            row.show_ids(&self.ids, shared);
        }
    }

    pub(crate) fn forget_numbers(&mut self) {
        for row in &mut self.rows {
            row.number = None;
        }
    }

    pub(crate) fn awaits_numbers(&self) -> bool {
        !self.ids.is_empty() && self.unnumbered
    }

    pub(crate) fn origins(&self) -> Vec<BlockId> {
        let kept = self.rows.iter().filter_map(|row| row.kept.as_ref());
        let mut origins: Vec<BlockId> = kept
            .flat_map(|kept| kept.from.iter().map(|(table, _)| table.clone()))
            .collect();
        origins.sort();
        origins.dedup();
        origins
    }

    pub(crate) fn shows_ids(&self) -> bool {
        !self.ids.is_empty()
    }

    pub(crate) fn at(&self, row: &RowId) -> Option<&Indexed> {
        self.positions.get(row).map(|&at| &self.rows[at])
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (&RowId, &HashMap<String, Cell>)> {
        self.rows.iter().map(|row| (&row.id, &row.cells))
    }

    pub(crate) fn cells(&self, row: &RowId) -> Option<&HashMap<String, Cell>> {
        Some(&self.rows[*self.positions.get(row)?].cells)
    }

    pub(crate) fn named(&self, rows: &[RowId]) -> Vec<&Indexed> {
        let mut at: Vec<usize> = rows
            .iter()
            .filter_map(|row| self.positions.get(row).copied())
            .collect();
        at.sort_unstable();
        at.dedup();
        at.into_iter().map(|at| &self.rows[at]).collect()
    }

    pub(crate) fn written_rows(&self) -> impl Iterator<Item = &RowId> {
        self.rows
            .iter()
            .filter(|row| row.written)
            .map(|row| &row.id)
    }

    pub(crate) fn row_ids(&self) -> Vec<RowId> {
        self.rows.iter().map(|row| row.id.clone()).collect()
    }

    fn reposition(&mut self, from: usize) {
        self.stamp = stamp();
        for (at, row) in self.rows.iter().enumerate().skip(from) {
            self.positions.insert(row.id.clone(), at);
        }
    }

    pub(crate) fn key_at(&self, place: Place<&RowId>) -> Result<String, Error> {
        crate::sort_key::at(&self.rows, &self.gone, place.map(RowId::as_str))
    }

    fn insert(&mut self, sort: String, id: RowId, number: Option<u64>) {
        let mut row = Indexed {
            sort,
            id,
            cells: HashMap::new(),
            written: false,
            number,
            kept: None,
        };
        row.show_ids(&self.ids, false);
        self.place(row);
    }

    fn place(&mut self, placed: Indexed) {
        let index = self.spot(&placed);
        self.rows.insert(index, placed);
        self.reposition(index);
        self.members = self.stamp;
    }

    fn spot(&self, placed: &Indexed) -> usize {
        let above = |row: &Indexed| order(row, placed).is_lt();
        self.rows.partition_point(above)
    }

    fn move_to(&mut self, row: &RowId, place: Place<&RowId>) -> Result<String, Error> {
        let &at = self.positions.get(row).ok_or(Error::NotFound)?;
        let mut moved = self.rows.remove(at);
        let sort = match self.key_at(place) {
            Ok(sort) => sort,
            Err(error) => {
                self.rows.insert(at, moved);
                return Err(error);
            }
        };
        moved.sort.clone_from(&sort);
        let index = self.spot(&moved);
        self.rows.insert(index, moved);
        self.reposition(at.min(index));
        Ok(sort)
    }

    pub(crate) fn holds(&self, row: &RowId, away: Option<&HashMap<RowId, usize>>) -> bool {
        self.positions.contains_key(row) || away.is_some_and(|away| away.contains_key(row))
    }

    fn remove(&mut self, row: &RowId) {
        if let Some(index) = self.positions.remove(row) {
            let gone = self.rows.remove(index);
            self.reposition(index);
            self.members = self.stamp;
            let shared = gone.shares_id();
            if !gone.sort.is_empty() {
                let gone = (gone.sort, gone.id.to_string());
                let above = |known: &Gone| order(known, &gone).is_lt();
                let index = self.gone.partition_point(above);
                self.gone.insert(index, gone);
            }
            if shared {
                self.fill_ids();
            }
        }
    }

    pub(crate) fn set(&mut self, row: &RowId, field: &FieldId, cell: &Cell) {
        self.stamp = stamp();
        if let Some(&index) = self.positions.get(row) {
            let links = |cell: Option<&Cell>| matches!(cell, Some(Cell::Links(_)));
            let held = self.rows[index].cells.get(field.as_str());
            if links(Some(cell)) || links(held) {
                self.links = self.stamp;
            }
            self.rows[index].set(field, cell.clone());
        }
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static ROWS_SOUGHT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Clone)]
enum Part {
    Rows,
    Row(usize),
    Cells(usize),
    Values(usize, String),
}

struct Walk<'a> {
    doc: &'a AutoCommit,
    shapes: &'a HashMap<String, Shape>,
    parts: HashMap<ObjId, Part>,
    rows: Vec<(model::Entry, Cells)>,
}

impl<'a> Walk<'a> {
    fn rows(
        doc: &'a AutoCommit,
        rows: &ObjId,
        shapes: &'a HashMap<String, Shape>,
        number_key: &str,
    ) -> (Vec<Indexed>, Vec<Gone>) {
        let mut walk = Self {
            doc,
            shapes,
            parts: HashMap::from([(rows.clone(), Part::Rows)]),
            rows: Vec::new(),
        };
        let mut within = None;
        for DocObjItem { obj, item } in doc.iter_at(rows, None) {
            if within.as_ref().is_none_or(|(known, _)| *known != obj) {
                let part = walk.part(&obj);
                within = Some((obj, part));
            }
            match (within.as_ref().and_then(|(_, part)| part.as_ref()), item) {
                (Some(Part::Values(row, field)), DocItem::List(item)) => {
                    values::add(&mut walk.rows[*row].1.held, field, &item);
                }
                (Some(part), DocItem::Map(item)) => {
                    if let Some((obj, _)) = &within {
                        walk.entry(obj, part, &item);
                    }
                }
                _ => {}
            }
        }
        let mut gone = Vec::new();
        let mut rows = Vec::with_capacity(walk.rows.len());
        for (row, cells) in walk.rows {
            if row.is_live() {
                rows.push(Indexed::of(&row, cells.read(shapes), number_key));
            } else {
                gone.extend(row.gone());
            }
        }
        rows.sort_by(order);
        gone.sort_by(order);
        (rows, gone)
    }

    fn part(&self, obj: &ObjId) -> Option<Part> {
        let part = self.parts.get(obj)?;
        match part {
            Part::Cells(row) if !self.rows[*row].0.is_live() => None,
            part => Some(part.clone()),
        }
    }

    fn entry(&mut self, obj: &ObjId, part: &Part, item: &MapRangeItem<'a>) {
        match part {
            Part::Rows if matches!(item.value, ValueRef::Object(ObjType::Map)) => {
                self.parts.insert(item.id(), Part::Row(self.rows.len()));
                self.rows
                    .push((model::Entry::new(&item.key), Cells::default()));
            }
            Part::Row(row) if item.key == CELLS => {
                if matches!(item.value, ValueRef::Object(_)) {
                    self.parts.insert(item.id(), Part::Cells(*row));
                }
            }
            Part::Row(row) => self.rows[*row].0.take(&item.key, &item.value),
            Part::Cells(row) => {
                let listed = matches!(item.value, ValueRef::Object(ObjType::List));
                if listed && self.shapes.get(&*item.key).is_some_and(Shape::holds_values) {
                    let values = Part::Values(*row, item.key.to_string());
                    self.parts.insert(item.id(), values);
                } else {
                    self.rows[*row].1.take(self.doc, obj, self.shapes, item);
                }
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct Cells {
    read: HashMap<String, Cell>,
    held: Vec<Held>,
}

impl Cells {
    fn take(
        &mut self,
        doc: &AutoCommit,
        cells: &ObjId,
        shapes: &HashMap<String, Shape>,
        item: &MapRangeItem<'_>,
    ) {
        let field = values::field_of(&item.key);
        let Some(shape) = shapes.get(field) else {
            return;
        };
        if shape.holds_values() {
            values::hold(doc, cells, item, &mut self.held);
        } else if field == item.key
            && let Some(cell) = cell(doc, shape.kind, item)
        {
            self.read.insert(field.to_string(), cell);
        }
    }

    fn read(mut self, shapes: &HashMap<String, Shape>) -> HashMap<String, Cell> {
        for held in self.held {
            let field = held.field().to_owned();
            let cell = held.cell(&shapes[&field]);
            if cell != Cell::Empty {
                self.read.insert(field, cell);
            }
        }
        self.read
    }
}

impl Indexed {
    fn read(
        doc: &AutoCommit,
        rows: &ObjId,
        row: &model::Entry,
        shapes: &HashMap<String, Shape>,
        number_key: &str,
    ) -> Self {
        Self::of(row, cells(doc, rows, &row.id, shapes), number_key)
    }

    fn of(row: &model::Entry, cells: HashMap<String, Cell>, number_key: &str) -> Self {
        Self {
            sort: row.sort().unwrap_or_default().to_string(),
            cells,
            id: RowId::stored(&row.id),
            number: row
                .get(number_key)
                .and_then(|number| number.parse().ok())
                .filter(|number| (1..=MAX_NUMBER).contains(number)),
            written: row.get(WRITTEN) == Some("true"),
            kept: Kept::read(row),
        }
    }

    pub(crate) fn brought(&self) -> Option<&NumberedId> {
        self.kept.as_ref()?.id.as_ref()
    }

    pub(crate) fn awaits_number(&self) -> bool {
        self.number.is_none() && self.brought().is_none()
    }

    pub(crate) fn shown_id(&self, database: &Database) -> Option<NumberedId> {
        if let Some(brought) = self.brought() {
            return Some(brought.clone());
        }
        let mut ids = database.fields.iter();
        let field = ids.find(|field| field.kind == FieldKind::Id)?;
        Some(NumberedId {
            prefix: field.prefix.clone(),
            number: Some(self.number?),
            shared: false,
            brought: true,
        })
    }

    fn shares_id(&self) -> bool {
        self.cells.values().any(Cell::shares_id)
    }

    fn show_ids(&mut self, ids: &[(FieldId, String)], shared: bool) {
        for (field, prefix) in ids {
            let id = self.brought().cloned().unwrap_or_else(|| NumberedId {
                prefix: prefix.clone(),
                number: self.number,
                shared,
                brought: false,
            });
            self.cells.insert(field.to_string(), Cell::Id(id));
        }
    }

    fn set(&mut self, field: &FieldId, value: Cell) {
        if value == Cell::Empty {
            self.cells.remove(field.as_str());
        } else {
            self.cells.insert(field.to_string(), value);
        }
    }
}

pub(crate) fn kind_name(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Text => "text",
        FieldKind::Number => "number",
        FieldKind::Select => "select",
        FieldKind::Date => "date",
        FieldKind::Checkbox => "checkbox",
        FieldKind::File => "file",
        FieldKind::Formula => "formula",
        FieldKind::Button => "button",
        FieldKind::Link => "link",
        FieldKind::Agent => "agent",
        FieldKind::Id => "id",
    }
}

pub(crate) fn kind(name: Option<&str>) -> Option<FieldKind> {
    Some(match name? {
        "text" => FieldKind::Text,
        "number" => FieldKind::Number,
        "select" => FieldKind::Select,
        "date" => FieldKind::Date,
        "checkbox" => FieldKind::Checkbox,
        "file" => FieldKind::File,
        "formula" => FieldKind::Formula,
        "button" => FieldKind::Button,
        "link" => FieldKind::Link,
        "agent" => FieldKind::Agent,
        "id" => FieldKind::Id,
        _ => return None,
    })
}

fn kind_label(kind: FieldKind) -> String {
    if kind == FieldKind::Id {
        return "ID".into();
    }
    let (first, rest) = kind_name(kind).split_at(1);
    first.to_uppercase() + rest
}

pub(crate) fn entry(doc: &AutoCommit, block: &BlockId) -> Result<ObjId, Error> {
    let entry = model::live(doc, BLOCKS, block.as_str()).ok_or(Error::NotFound)?;
    if model::string(doc, &entry, KIND).as_deref() != Some(DATABASE) {
        return Err(Error::NotFound);
    }
    Ok(entry)
}

pub(crate) fn map(doc: &AutoCommit, entry: &ObjId, key: &str) -> Result<ObjId, Error> {
    model::child(doc, entry, key).ok_or_else(|| Error::Document(format!("no {key} map")))
}

pub(crate) fn any_entry(doc: &AutoCommit, block: &BlockId) -> Option<ObjId> {
    model::child(doc, &model::child(doc, &ROOT, BLOCKS)?, block.as_str())
}

pub(crate) fn any_row(doc: &AutoCommit, block: &BlockId, row: &RowId) -> Option<ObjId> {
    let rows = model::child(doc, &any_entry(doc, block)?, ROWS)?;
    model::child(doc, &rows, row.as_str())
}

fn shapes(doc: &AutoCommit, fields: &ObjId) -> HashMap<String, Shape> {
    let fields = listed(doc, fields).into_iter();
    fields
        .map(|field| (field.id.to_string(), Shape::of(&field)))
        .collect()
}

fn holds_several(doc: &AutoCommit, entry: &ObjId, kind: FieldKind) -> bool {
    let stored = match doc.get(entry, SEVERAL) {
        Ok(Some((Value::Scalar(value), _))) => value.as_bool(),
        _ => None,
    };
    match kind {
        FieldKind::Link => stored.unwrap_or(true),
        FieldKind::Select => stored.unwrap_or(false),
        _ => false,
    }
}

pub(crate) fn holds(
    doc: &AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
) -> Result<(FieldKind, bool), Error> {
    let (entry, kind) = field(doc, block, field_id)?;
    Ok((kind, holds_several(doc, &entry, kind)))
}

fn fitted(
    doc: &AutoCommit,
    field: &ObjId,
    kind: FieldKind,
    value: &Cell,
    held: usize,
) -> Result<Cell, Error> {
    let given = values::distinct(values::ids(value));
    let several = holds_several(doc, field, kind);
    if !values::fits(given.len(), held) {
        return Err(Error::TooMany);
    }
    if given.len() > 1 && !several {
        return Err(Error::WrongKind);
    }
    if kind == FieldKind::Link {
        return Ok(values::holding(kind, several, &given));
    }
    let options = map(doc, field, OPTIONS)?;
    let mut placed = Vec::with_capacity(given.len());
    for id in given {
        let option = model::live_in(doc, &options, id).ok_or(Error::NotFound)?;
        placed.push((model::string(doc, &option, SORT), id));
    }
    placed.sort_unstable_by(|(one, a), (other, b)| {
        crate::sort_key::compare((one.as_deref(), a), (other.as_deref(), b))
    });
    let ids: Vec<&str> = placed.into_iter().map(|(_, id)| id).collect();
    Ok(values::holding(kind, several, &ids))
}

pub(crate) fn shape(doc: &AutoCommit, block: &BlockId, field: &FieldId) -> Result<Shape, Error> {
    let fields = map(doc, &entry(doc, block)?, FIELDS)?;
    let entry = model::entry_in(doc, &fields, field.as_str()).ok_or(Error::NotFound)?;
    let field = read_field(doc, &fields, entry).ok_or(Error::NotFound)?;
    Ok(Shape::of(&field))
}

pub(crate) fn create(doc: &mut AutoCommit, block: &BlockId) -> Result<(), Error> {
    let entry = model::insert(doc, BLOCKS, block.as_str(), &[(KIND, DATABASE)])?;
    let fields = doc.put_object(&entry, FIELDS, ObjType::Map)?;
    doc.put_object(&entry, ROWS, ObjType::Map)?;
    add_field_to(
        doc,
        &fields,
        &FieldId::new()?,
        Place::First,
        "Name",
        FieldKind::Text,
    )?;
    Ok(())
}

fn add_field_to(
    doc: &mut AutoCommit,
    fields: &ObjId,
    field: &FieldId,
    place: Place<&FieldId>,
    name: &str,
    kind: FieldKind,
) -> Result<(), Error> {
    let siblings = Siblings::read(doc, fields, |_| true);
    if siblings.living.len() >= MAX_FIELDS {
        return Err(Error::TooMany);
    }
    if kind == FieldKind::Agent
        && siblings
            .living
            .iter()
            .any(|field| self::kind(field.get(KIND)) == Some(FieldKind::Agent))
    {
        return Err(Error::TooMany);
    }
    let sort = siblings.key(place.map(|after| after.as_str()))?;
    let entry = insert_new(
        doc,
        fields,
        field.as_str(),
        &[(NAME, name), (KIND, kind_name(kind)), (SORT, &sort)],
    )?;
    doc.put_object(&entry, OPTIONS, ObjType::Map)?;
    Ok(())
}

pub(crate) fn add_field(
    doc: &mut AutoCommit,
    block: &BlockId,
    place: Place<&FieldId>,
    name: &str,
    kind: FieldKind,
) -> Result<FieldId, Error> {
    let fields = map(doc, &entry(doc, block)?, FIELDS)?;
    let field = FieldId::new()?;
    add_field_to(doc, &fields, &field, place, name, kind)?;
    Ok(field)
}

pub(crate) fn change_field(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    change: &crate::FieldChange,
) -> Result<(), Error> {
    let id = &change.field;
    let holds_text = convertible(change.kind);
    let given = match change.kind {
        FieldKind::File | FieldKind::Link => true,
        FieldKind::Formula | FieldKind::Button => !change.added,
        _ => holds_text,
    };
    if !given {
        return Err(Error::WrongKind);
    }
    if change.added {
        let fields = map(doc, &entry(doc, block)?, FIELDS)?;
        add_field_to(doc, &fields, id, Place::Last, &change.name, change.kind)?;
        if values::holds_values(change.kind) {
            let (entry, _) = field(doc, block, id)?;
            doc.put(&entry, SEVERAL, change.several)?;
        }
    } else {
        let to = (change.kind, change.several);
        let held = holds(doc, block, id)?;
        if held != to {
            match holds_text && convertible(held.0) || held.0 == change.kind {
                true => set_kind(doc, index, block, id, to)?,
                false => replace_kind(doc, index, block, id, to)?,
            }
        }
        rename_field(doc, block, id, &change.name)?;
    }
    if change.kind == FieldKind::Number {
        set_format(doc, block, id, &change.format)?;
    }
    if change.found {
        let (entry, _) = field(doc, block, id)?;
        return Ok(doc.put(&entry, FOUND, true)?);
    }
    choose_kind(doc, block, id).map(drop)
}

pub(crate) fn choose_kind(
    doc: &mut AutoCommit,
    block: &BlockId,
    id: &FieldId,
) -> Result<bool, Error> {
    let (entry, _) = field(doc, block, id)?;
    let found = doc.get(&entry, FOUND)?.is_some();
    if found {
        doc.delete(&entry, FOUND)?;
    }
    Ok(found)
}

fn replace_kind(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    id: &FieldId,
    (to, several): (FieldKind, bool),
) -> Result<(), Error> {
    let (field_entry, _) = field(doc, block, id)?;
    let holds = |row: &Indexed| row.cells.contains_key(id.as_str());
    if doc.get(&field_entry, FOUND)?.is_none() && index.rows.iter().any(holds) {
        return Err(Error::WrongKind);
    }
    for own in [LINK, FORMULA] {
        if doc.get(&field_entry, own)?.is_some() {
            doc.delete(&field_entry, own)?;
        }
    }
    if values::holds_values(to) {
        doc.put(&field_entry, SEVERAL, several)?;
    }
    let rows = map(doc, &entry(doc, block)?, ROWS)?;
    index.stamp = stamp();
    for row in &mut index.rows {
        if row.cells.contains_key(id.as_str()) {
            let entry = model::child(doc, &rows, row.id.as_str()).ok_or(Error::NotFound)?;
            put_cell(doc, &map(doc, &entry, CELLS)?, id.as_str(), &Cell::Empty)?;
            row.set(id, Cell::Empty);
        }
    }
    Ok(doc.put(&field_entry, KIND, kind_name(to))?)
}

pub(crate) fn turn_into_text(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    id: &FieldId,
    texts: Vec<(RowId, String)>,
) -> Result<(), Error> {
    replace_kind(doc, index, block, id, (FieldKind::Text, false))?;
    let rows = map(doc, &entry(doc, block)?, ROWS)?;
    for (row, text) in texts {
        let entry = model::child(doc, &rows, row.as_str()).ok_or(Error::NotFound)?;
        let text = Cell::Text(text);
        put_plain(doc, &map(doc, &entry, CELLS)?, id.as_str(), &text)?;
        index.set(&row, id, &text);
    }
    Ok(())
}

pub(crate) fn mark_from_app(
    doc: &mut AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
) -> Result<(), Error> {
    let (entry, _) = field(doc, block, field_id)?;
    Ok(doc.put(&entry, FROM_APP, true)?)
}

pub(crate) fn from_app(doc: &AutoCommit, block: &BlockId) -> Result<HashSet<FieldId>, Error> {
    let fields = model::sorted_in(doc, &map(doc, &entry(doc, block)?, FIELDS)?);
    let brought = fields.iter().filter(|field| field.get(FROM_APP).is_some());
    Ok(brought.map(|field| FieldId::stored(&field.id)).collect())
}

pub(crate) fn hold_several(
    doc: &mut AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
    several: bool,
) -> Result<(), Error> {
    let (entry, _) = field(doc, block, field_id)?;
    doc.put(&entry, SEVERAL, several)?;
    Ok(())
}

pub(crate) fn field(
    doc: &AutoCommit,
    block: &BlockId,
    field: &FieldId,
) -> Result<(ObjId, FieldKind), Error> {
    let fields = map(doc, &entry(doc, block)?, FIELDS)?;
    let entry = model::live_in(doc, &fields, field.as_str()).ok_or(Error::NotFound)?;
    let kind = kind(model::string(doc, &entry, KIND).as_deref()).ok_or(Error::NotFound)?;
    Ok((entry, kind))
}

pub(crate) fn field_kind(
    doc: &AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
) -> Result<FieldKind, Error> {
    Ok(field(doc, block, field_id)?.1)
}

pub(crate) fn rename_field(
    doc: &mut AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
    name: &str,
) -> Result<(), Error> {
    let (entry, _) = field(doc, block, field_id)?;
    Ok(doc.put(&entry, NAME, name)?)
}

pub(crate) fn set_formula(
    doc: &mut AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
    formula: &str,
) -> Result<(), Error> {
    let (entry, kind) = field(doc, block, field_id)?;
    if kind != FieldKind::Formula {
        return Err(Error::WrongKind);
    }
    crate::calculation::check_formula(formula)?;
    Ok(doc.put(&entry, FORMULA, formula)?)
}

pub(crate) fn set_format(
    doc: &mut AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
    format: &NumberFormat,
) -> Result<(), Error> {
    let (entry, kind) = field(doc, block, field_id)?;
    if !matches!(kind, FieldKind::Number | FieldKind::Formula) {
        return Err(Error::WrongKind);
    }
    let currency = match &format.style {
        NumberStyle::Currency(code) => {
            code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_uppercase())
        }
        _ => true,
    };
    if !currency
        || format
            .decimals
            .is_some_and(|decimals| decimals > MAX_DECIMALS)
    {
        return Err(Error::WrongKind);
    }
    Ok(doc.put(
        &entry,
        FORMAT,
        serde_json::to_string(format).map_err(|_| Error::WrongKind)?,
    )?)
}

const SHOWN_KEPT: usize = 3;

pub(crate) fn convertible(kind: FieldKind) -> bool {
    matches!(
        kind,
        FieldKind::Text
            | FieldKind::Number
            | FieldKind::Select
            | FieldKind::Date
            | FieldKind::Checkbox
    )
}

pub(crate) fn set_kind(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    field_id: &FieldId,
    (to, several): (FieldKind, bool),
) -> Result<(), Error> {
    let (field_entry, from) = field(doc, block, field_id)?;
    if !convertible(from) || !convertible(to) || (several && to != FieldKind::Select) {
        return Err(Error::WrongKind);
    }
    if from == to {
        return Err(Error::NoChange);
    }
    let block_entry = entry(doc, block)?;
    let rows = map(doc, &block_entry, ROWS)?;
    let (names, mut by_name) = option_names(doc, &field_entry);
    let key = field_id.as_str();
    let fresh = if to == FieldKind::Select {
        let cells = index.rows.iter().filter_map(|row| row.cells.get(key));
        fresh_options(cells, &names, &by_name, several)?
    } else {
        Vec::new()
    };
    doc.put(&field_entry, KIND, kind_name(to))?;
    if to == FieldKind::Select {
        doc.put(&field_entry, SEVERAL, several)?;
    }
    for name in fresh {
        let option = add_option(doc, block, field_id, &name, (by_name.len() % 10) as u8)?;
        by_name.insert(name, option.to_string());
    }
    let shape = shape(doc, block, field_id)?;
    index.stamp = stamp();
    for row in &mut index.rows {
        let Some(cell) = row.cells.get(key) else {
            continue;
        };
        let text = display(cell, &names);
        let converted = if several {
            let chosen = values::split_names(&text).into_iter();
            shape.cell(
                chosen
                    .filter_map(|name| by_name.get(&name).cloned())
                    .collect(),
            )
        } else {
            converted(cell, &text, to, &by_name)
        };
        let entry = model::child(doc, &rows, row.id.as_str()).ok_or(Error::NotFound)?;
        put_cell(doc, &map(doc, &entry, CELLS)?, key, &converted)?;
        row.set(field_id, converted);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Surplus {
    pub rows: usize,
    pub count: usize,
    pub shown: Vec<Row>,
}

pub(crate) type Live<'a> = &'a dyn Fn(&str) -> bool;

fn kept<'a>(row: &'a Indexed, field: &FieldId, live: Live) -> Vec<&'a str> {
    let mut held = row
        .cells
        .get(field.as_str())
        .map_or_else(Vec::new, values::ids);
    held.retain(|id| live(id));
    held
}

pub(crate) fn surplus(
    index: &Index,
    database: &Database,
    field: &FieldId,
    live: Live,
    (start, limit): (usize, usize),
) -> Result<Surplus, Error> {
    if !Shape::of(database.field(field)?).holds_values() {
        return Err(Error::WrongKind);
    }
    let fields: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
    let rows = index.rows.iter();
    let crowded: Vec<&Indexed> = rows
        .filter(|row| kept(row, field, live).len() > 1)
        .collect();
    let shown = crowded.iter().skip(start).take(limit);
    Ok(Surplus {
        rows: index.rows.len(),
        count: crowded.len(),
        shown: shown
            .map(|row| crate::database_query::shown(&fields, row))
            .collect(),
    })
}

pub(crate) struct Rest<'a> {
    pub(crate) field: Option<&'a FieldId>,
    pub(crate) names: &'a HashMap<String, String>,
}

pub(crate) fn set_several(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    field_id: &FieldId,
    several: bool,
    live: Live,
    rest: &Rest,
) -> Result<(), Error> {
    let known = shape(doc, block, field_id)?;
    if !known.holds_values() {
        return Err(Error::WrongKind);
    }
    if known.several == several {
        return Err(Error::NoChange);
    }
    let (field_entry, _) = field(doc, block, field_id)?;
    doc.put(&field_entry, SEVERAL, several)?;
    if !several {
        let mut narrowed: Vec<(RowId, Cell, Vec<String>)> = Vec::new();
        for row in &index.rows {
            let left = kept(row, field_id, live);
            let held = row.cells.get(field_id.as_str());
            let stands = held.and_then(|cell| values::ids(cell).first().copied());
            if left.len() > 1 || (!left.is_empty() && left.first().copied() != stands) {
                let first = values::holding(known.kind, false, &left[..1]);
                let others = left[1..].iter().filter_map(|id| rest.names.get(*id));
                narrowed.push((row.id.clone(), first, others.cloned().collect()));
            }
        }
        for (row, first, others) in narrowed {
            if let Some(rest) = rest.field.filter(|_| !others.is_empty()) {
                let others = values::join_names(others.iter().map(String::as_str));
                set_cell(doc, index, block, &row, rest, &Cell::Text(others), &[])?;
            }
            set_cell(doc, index, block, &row, field_id, &first, &[])?;
        }
    }
    *index = Index::read(doc, block)?;
    Ok(())
}

fn option_names(
    doc: &AutoCommit,
    field: &ObjId,
) -> (HashMap<String, String>, HashMap<String, String>) {
    let mut names = HashMap::new();
    let mut by_name = HashMap::new();
    if let Some(options) = model::child(doc, field, OPTIONS) {
        for option in model::sorted_in(doc, &options) {
            let name = option.get(NAME).unwrap_or_default().to_owned();
            by_name.insert(name.clone(), option.id.clone());
            names.insert(option.id, name);
        }
    }
    (names, by_name)
}

fn fresh_options<'a>(
    cells: impl Iterator<Item = &'a Cell>,
    names: &HashMap<String, String>,
    by_name: &HashMap<String, String>,
    several: bool,
) -> Result<Vec<String>, Error> {
    let mut seen = HashSet::new();
    let mut fresh = Vec::new();
    for cell in cells {
        let text = display(cell, names);
        let found = if several {
            values::split_names(&text)
        } else {
            vec![text]
        };
        if found.len() > values::MAX_VALUES {
            return Err(Error::TooMany);
        }
        for name in found {
            if !name.is_empty() && !by_name.contains_key(&name) && seen.insert(name.clone()) {
                fresh.push(name);
                if names.len() + fresh.len() > MAX_OPTIONS {
                    return Err(Error::TooMany);
                }
            }
        }
    }
    Ok(fresh)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Conversion {
    pub values: usize,
    pub fitting: usize,
    pub kept: Vec<String>,
}

pub(crate) fn conversion(
    doc: &AutoCommit,
    block: &BlockId,
    known: &Field,
    rows: &[Row],
    (to, several): (FieldKind, bool),
) -> Result<Conversion, Error> {
    if !convertible(known.kind) || !convertible(to) {
        return Err(Error::WrongKind);
    }
    let (names, by_name) = option_names(doc, &field(doc, block, &known.id)?.0);
    let cells = || rows.iter().filter_map(|row| row.cell(&known.id));
    if to == FieldKind::Select {
        fresh_options(cells(), &names, &by_name, several)?;
    }
    let mut told = Conversion::default();
    for cell in cells() {
        let text = display(cell, &names);
        if text.trim().is_empty() {
            continue;
        }
        told.values += 1;
        let changes = !matches!(to, FieldKind::Text | FieldKind::Select);
        if changes && matches!(converted(cell, &text, to, &HashMap::new()), Cell::Text(_)) {
            if told.kept.len() < SHOWN_KEPT && !told.kept.contains(&text) {
                told.kept.push(text);
            }
        } else {
            told.fitting += 1;
        }
    }
    Ok(told)
}

pub(crate) fn display(cell: &Cell, names: &HashMap<String, String>) -> String {
    match cell {
        Cell::Empty => String::new(),
        Cell::Text(text) | Cell::Date(text) => text.clone(),
        Cell::Number(number) => number.to_string(),
        Cell::Select(option) => names.get(option.as_str()).cloned().unwrap_or_default(),
        Cell::Options(options) => values::join_names(
            options
                .iter()
                .filter_map(|option| names.get(option.as_str()))
                .map(String::as_str),
        ),
        Cell::Checkbox(true) => "true".into(),
        Cell::Checkbox(false) => String::new(),
        Cell::Files(_) | Cell::Links(_) | Cell::Agent(_) | Cell::Id(_) => String::new(),
    }
}

pub(crate) fn converted(
    cell: &Cell,
    text: &str,
    to: FieldKind,
    options: &HashMap<String, String>,
) -> Cell {
    let kept = || {
        if text.is_empty() {
            Cell::Empty
        } else {
            Cell::Text(text.to_string())
        }
    };
    let trimmed = text.trim();
    match (to, cell) {
        (FieldKind::Text, _) => kept(),
        (FieldKind::Number, Cell::Number(number)) => Cell::Number(*number),
        (FieldKind::Number, Cell::Checkbox(ticked)) => {
            if *ticked {
                Cell::Number(1.0)
            } else {
                Cell::Empty
            }
        }
        (FieldKind::Number, _) => {
            let plain: String = trimmed.chars().filter(|c| *c != ',').collect();
            match plain.parse::<f64>() {
                _ if trimmed.is_empty() => Cell::Empty,
                Ok(number) if number.is_finite() => Cell::Number(number),
                _ => kept(),
            }
        }
        (FieldKind::Date, Cell::Date(date)) => Cell::Date(date.clone()),
        (FieldKind::Date, _) if valid_date(trimmed) => Cell::Date(trimmed.to_string()),
        (FieldKind::Date, _) => kept(),
        (FieldKind::Checkbox, Cell::Checkbox(ticked)) => Cell::Checkbox(*ticked),
        (FieldKind::Checkbox, Cell::Number(number)) => Cell::Checkbox(*number != 0.0),
        (FieldKind::Checkbox, _) => match trimmed.to_lowercase().as_str() {
            "" => Cell::Empty,
            "true" | "yes" | "x" | "✓" => Cell::Checkbox(true),
            "false" | "no" => Cell::Checkbox(false),
            _ => kept(),
        },
        (FieldKind::Select, _) => match options.get(text) {
            Some(option) if !text.is_empty() => Cell::Select(OptionId::stored(option)),
            _ => Cell::Empty,
        },
        _ => kept(),
    }
}

pub(crate) fn remove_field(
    doc: &mut AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
) -> Result<(), Error> {
    let (entry, _) = field(doc, block, field_id)?;
    model::mark_deleted(doc, &entry)
}

fn select_options(doc: &AutoCommit, block: &BlockId, field_id: &FieldId) -> Result<ObjId, Error> {
    let (entry, kind) = field(doc, block, field_id)?;
    if kind != FieldKind::Select {
        return Err(Error::WrongKind);
    }
    map(doc, &entry, OPTIONS)
}

pub(crate) fn add_option(
    doc: &mut AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
    name: &str,
    color: u8,
) -> Result<OptionId, Error> {
    let option = OptionId::new()?;
    add_option_as(doc, block, field_id, &option, name, color)?;
    Ok(option)
}

pub(crate) fn add_option_as(
    doc: &mut AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
    option: &OptionId,
    name: &str,
    color: u8,
) -> Result<(), Error> {
    let options = select_options(doc, block, field_id)?;
    let siblings = Siblings::read(doc, &options, |_| true);
    if siblings.living.len() >= MAX_OPTIONS {
        return Err(Error::TooMany);
    }
    let sort = siblings.key(Place::Last)?;
    let fields = [(NAME, name), (COLOR, &color.to_string()), (SORT, &sort)];
    insert_new(doc, &options, option.as_str(), &fields)?;
    Ok(())
}

fn insert_new(
    doc: &mut AutoCommit,
    map: &ObjId,
    id: &str,
    fields: &[(&str, &str)],
) -> Result<ObjId, Error> {
    if model::child(doc, map, id).is_some() {
        return Err(crate::id::taken());
    }
    model::insert_in(doc, map, id, fields)
}

pub(crate) fn set_option(
    doc: &mut AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
    option: &OptionId,
    name: &str,
    color: u8,
) -> Result<(), Error> {
    let options = select_options(doc, block, field_id)?;
    let option_entry = model::live_in(doc, &options, option.as_str()).ok_or(Error::NotFound)?;
    doc.put(&option_entry, NAME, name)?;
    Ok(doc.put(&option_entry, COLOR, color.to_string())?)
}

pub(crate) fn remove_option(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    field_id: &FieldId,
    option: &OptionId,
) -> Result<(), Error> {
    let options = select_options(doc, block, field_id)?;
    let option_entry = model::live_in(doc, &options, option.as_str()).ok_or(Error::NotFound)?;
    let holders: Vec<(RowId, Cell)> = index
        .entries()
        .filter_map(|(row, cells)| Some((row.clone(), cells.get(field_id.as_str())?.clone())))
        .filter(|(_, cell)| values::ids(cell).contains(&option.as_str()))
        .collect();
    let holds = holds(doc, block, field_id)?;
    let gone = Cell::Select(option.clone());
    for (row, held) in holders {
        let left = values::changed(holds, Some(&held), &Cell::Empty, &gone);
        set_cell(doc, index, block, &row, field_id, &left, &[])?;
    }
    model::mark_deleted(doc, &option_entry)
}

pub(crate) fn add_row(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    place: Place<&RowId>,
) -> Result<RowId, Error> {
    let row = RowId::new()?;
    add_row_as(doc, index, block, place, &row)?;
    Ok(row)
}

pub(crate) fn add_row_as(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    place: Place<&RowId>,
    row: &RowId,
) -> Result<(), Error> {
    if index.awaits_numbers() {
        numbering::number_rows(doc, index, block, None)?;
    }
    let table = entry(doc, block)?;
    let rows = map(doc, &table, ROWS)?;
    let sort = index.key_at(place)?;
    let entry = insert_new(doc, &rows, row.as_str(), &[(SORT, &sort)])?;
    doc.put_object(&entry, CELLS, ObjType::Map)?;
    let number = match index.ids.is_empty() {
        true => None,
        false => numbering::number_row(doc, &table, &entry)?,
    };
    index.insert(sort, row.clone(), number);
    Ok(())
}

pub(crate) fn link_target(
    doc: &AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
) -> Result<Option<BlockId>, Error> {
    let (entry, _) = field(doc, block, field_id)?;
    Ok(model::string(doc, &entry, LINK).map(|table| BlockId::stored(&table)))
}

pub(crate) fn link_targets(doc: &AutoCommit, block: &BlockId) -> Result<Vec<BlockId>, Error> {
    let block_entry = entry(doc, block)?;
    let fields = map(doc, &block_entry, FIELDS)?;
    Ok(model::sorted_in(doc, &fields)
        .iter()
        .filter_map(|field| field.get(LINK).map(BlockId::stored))
        .collect())
}

pub(crate) fn set_link(
    doc: &mut AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
    table: Option<&BlockId>,
) -> Result<(), Error> {
    let (entry, kind) = field(doc, block, field_id)?;
    if kind != FieldKind::Link {
        return Err(Error::WrongKind);
    }
    match table {
        Some(table) => doc.put(&entry, LINK, table.as_str())?,
        None if doc.get(&entry, LINK)?.is_some() => doc.delete(&entry, LINK)?,
        None => {}
    }
    Ok(())
}

pub(crate) fn row_exists(doc: &AutoCommit, block: &BlockId, row_id: &RowId) -> Result<(), Error> {
    row(doc, block, row_id).map(|_| ())
}

pub(crate) fn linkable(doc: &AutoCommit, block: &BlockId, row: &RowId) -> Result<(), Error> {
    match row_move::moved(doc, block, row) {
        Some(_) => Ok(()),
        None => row_exists(doc, block, row),
    }
}

pub(crate) fn shows_field(
    doc: &AutoCommit,
    block: &BlockId,
    field: &str,
    option: Option<&str>,
) -> bool {
    let fields = entry(doc, block).and_then(|entry| map(doc, &entry, FIELDS));
    let Some(field) = (fields.ok()).and_then(|fields| model::live_in(doc, &fields, field)) else {
        return false;
    };
    option.is_none_or(|option| {
        let options = model::child(doc, &field, OPTIONS);
        options.is_some_and(|options| model::live_in(doc, &options, option).is_some())
    })
}

pub(crate) fn row_existed(
    doc: &AutoCommit,
    block: &BlockId,
    row: &RowId,
    at: &[ChangeHash],
) -> bool {
    let child = |parent: &ObjId, key: &str| match doc.get_at(parent, key, at) {
        Ok(Some((Value::Object(_), id))) => Some(id),
        _ => None,
    };
    let live = |parent: &ObjId, key: &str| {
        child(parent, key).filter(|entry| {
            matches!(
                doc.get_at(entry, model::DELETED, at),
                Ok(Some((Value::Scalar(deleted), _))) if deleted.as_ref() == &ScalarValue::Boolean(false)
            )
        })
    };
    child(&ROOT, BLOCKS)
        .and_then(|blocks| live(&blocks, block.as_str()))
        .and_then(|entry| child(&entry, ROWS))
        .is_some_and(|rows| live(&rows, row.as_str()).is_some())
}

fn row(doc: &AutoCommit, block: &BlockId, row: &RowId) -> Result<ObjId, Error> {
    let rows = map(doc, &entry(doc, block)?, ROWS)?;
    model::live_in(doc, &rows, row.as_str()).ok_or(Error::NotFound)
}

pub(crate) fn move_row(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    place: Place<&RowId>,
) -> Result<(), Error> {
    let entry = row(doc, block, row_id)?;
    let sort = index.move_to(row_id, place)?;
    Ok(doc.put(&entry, SORT, sort)?)
}

pub(crate) fn remove_row(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
) -> Result<(), Error> {
    let entry = row(doc, block, row_id)?;
    model::mark_deleted(doc, &entry)?;
    index.remove(row_id);
    Ok(())
}

pub(crate) fn any_cell(
    doc: &AutoCommit,
    block: &BlockId,
    row: &RowId,
    field: &Field,
) -> Option<Cell> {
    let blocks = model::child(doc, &automerge::ROOT, BLOCKS)?;
    let rows = model::child(doc, &model::child(doc, &blocks, block.as_str())?, ROWS)?;
    let fields = model::child(doc, &model::child(doc, &blocks, block.as_str())?, FIELDS)?;
    let mut shape = Shape::of(field);
    if let Some(then) = model::entry_in(doc, &fields, field.id.as_str())
        .and_then(|entry| read_field(doc, &fields, entry))
    {
        shape = Shape::of(&Field {
            kind: field.kind,
            several: field.several,
            ..then
        });
    }
    let shapes = HashMap::from([(field.id.to_string(), shape)]);
    cells(doc, &rows, row.as_str(), &shapes).remove(field.id.as_str())
}

pub(crate) fn numbered_row(
    doc: &AutoCommit,
    block: &BlockId,
    row: &RowId,
    database: &Database,
) -> Result<Option<(Option<String>, bool)>, Error> {
    let entry = entry(doc, block)?;
    let rows = map(doc, &entry, ROWS)?;
    let Some(stored) = model::entry_in(doc, &rows, row.as_str()) else {
        return Ok(None);
    };
    let number_key = numbering::number_key(doc, &entry);
    let read = Indexed::read(doc, &rows, &stored, &HashMap::new(), &number_key);
    let mut fields = database.fields.iter();
    let id = fields.find(|field| field.kind == FieldKind::Id);
    let shown_id = id.map(|field| {
        let numbered = || NumberedId {
            prefix: field.prefix.clone(),
            number: read.number,
            shared: false,
            brought: false,
        };
        read.brought().cloned().unwrap_or_else(numbered).to_string()
    });
    Ok(Some((shown_id, read.written)))
}

pub(crate) fn row_cells(
    doc: &AutoCommit,
    block: &BlockId,
    row_id: &RowId,
) -> Option<Vec<(Field, Cell)>> {
    row(doc, block, row_id).ok()?;
    let entry = entry(doc, block).ok()?;
    let fields = map(doc, &entry, FIELDS).ok()?;
    let rows = map(doc, &entry, ROWS).ok()?;
    let mut held = cells(doc, &rows, row_id.as_str(), &shapes(doc, &fields));
    let fields = listed(doc, &fields).into_iter();
    Some(
        fields
            .filter_map(|field| Some((held.remove(field.id.as_str())?, field)))
            .map(|(cell, field)| (field, cell))
            .collect(),
    )
}

pub(crate) fn mark_row(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    written: bool,
) -> Result<bool, Error> {
    let entry = match row(doc, block, row_id) {
        Ok(entry) => entry,
        Err(Error::NotFound) => return Ok(false),
        Err(error) => return Err(error),
    };
    if flagged(doc, &entry)? == written {
        return Ok(false);
    }
    doc.put(&entry, WRITTEN, written)?;
    if let Some(&at) = index.positions.get(row_id) {
        index.rows[at].written = written;
    }
    Ok(true)
}

fn flagged(doc: &AutoCommit, entry: &ObjId) -> Result<bool, Error> {
    Ok(matches!(
        doc.get(entry, WRITTEN)?,
        Some((Value::Scalar(value), _)) if value.as_ref() == &ScalarValue::Boolean(true)
    ))
}

pub(crate) fn valid_date(date: &str) -> bool {
    let number = |text: &str, digits: usize| {
        (text.len() == digits && text.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| text.parse::<u32>().ok())
            .flatten()
    };
    let mut parts = date.split('-');
    let (Some(year), Some(month), Some(of_month), None) = (
        parts.next().and_then(|part| number(part, 4)),
        parts.next().and_then(|part| number(part, 2)),
        parts.next().and_then(|part| number(part, 2)),
        parts.next(),
    ) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&of_month)
}

pub(crate) fn check_cell(
    doc: &AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
    value: &Cell,
    held: usize,
) -> Result<FieldKind, Error> {
    let (field_entry, kind) = field(doc, block, field_id)?;
    match (kind, value) {
        (FieldKind::Id, _) => return Err(Error::WrongKind),
        (FieldKind::File, Cell::Files(files)) if files.len() > MAX_FILES => {
            return Err(Error::TooMany);
        }
        (FieldKind::Link, Cell::Links(_)) if model::string(doc, &field_entry, LINK).is_none() => {
            return Err(Error::WrongKind);
        }
        (_, Cell::Empty) => {}
        (kind, value) if !of_kind(kind, value) => return Err(Error::WrongKind),
        (FieldKind::Select | FieldKind::Link, value) => {
            fitted(doc, &field_entry, kind, value, held)?;
        }
        _ => {}
    }
    Ok(kind)
}

pub(crate) fn of_kind(kind: FieldKind, value: &Cell) -> bool {
    match (kind, value) {
        (FieldKind::Number, Cell::Number(number)) => number.is_finite(),
        (FieldKind::Date, Cell::Date(date)) => valid_date(date),
        (FieldKind::File, Cell::Files(_))
        | (FieldKind::Text, Cell::Text(_))
        | (FieldKind::Checkbox, Cell::Checkbox(_))
        | (FieldKind::Select, Cell::Select(_) | Cell::Options(_))
        | (FieldKind::Link, Cell::Links(_)) => true,
        _ => false,
    }
}

pub(crate) fn set_cell(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    field_id: &FieldId,
    value: &Cell,
    gone: &[String],
) -> Result<(), Error> {
    let cells = index.cells(row_id).ok_or(Error::NotFound)?;
    let held = cells.get(field_id.as_str()).map_or(0, values::count);
    check_cell(doc, block, field_id, value, held.saturating_sub(gone.len()))?;
    write_cell(doc, index, block, row_id, field_id, value, gone)
}

pub(crate) fn carry_cell(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row: &RowId,
    field: &FieldId,
    value: &Cell,
) -> Result<(), Error> {
    match value {
        Cell::Agent(worker) => set_worker(doc, index, block, row, field, worker),
        value => set_cell(doc, index, block, row, field, value, &[]),
    }
}

pub(crate) fn set_worker(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    field_id: &FieldId,
    worker: &crate::Worker,
) -> Result<(), Error> {
    if field_kind(doc, block, field_id)? != FieldKind::Agent {
        return Err(Error::WrongKind);
    }
    let cell = Cell::Agent(Box::new(worker.clone()));
    write_cell(doc, index, block, row_id, field_id, &cell, &[])
}

fn write_cell(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    field_id: &FieldId,
    value: &Cell,
    gone: &[String],
) -> Result<(), Error> {
    let (field_entry, kind) = field(doc, block, field_id)?;
    let cells = map(doc, &row(doc, block, row_id)?, CELLS)?;
    let key = field_id.as_str();
    let stored = match (kind, value) {
        (FieldKind::Select | FieldKind::Link, value) => {
            let given = values::count(value);
            fitted(doc, &field_entry, kind, value, given)?
        }
        (_, Cell::Number(number)) => Cell::Number(*number + 0.0),
        (_, Cell::Files(files)) if files.is_empty() => Cell::Empty,
        (_, value) => value.clone(),
    };
    if !holds_several(doc, &field_entry, kind) {
        put_cell(doc, &cells, key, &stored)?;
        index.set(row_id, field_id, &stored);
        return Ok(());
    }
    if kind == FieldKind::Link {
        values::put(doc, &cells, key, &stored, gone)?;
        let held = values::stored(doc, &cells, key)?;
        let held: Vec<&String> = held.iter().map(|(_, id)| id).collect();
        index.set(row_id, field_id, &values::holding(kind, true, &held));
        return Ok(());
    }
    let options = map(doc, &field_entry, OPTIONS)?;
    let held = values::stored(doc, &cells, key)?.into_iter();
    let gone: Vec<String> = held
        .map(|(_, id)| id)
        .filter(|id| model::live_in(doc, &options, id).is_none())
        .collect();
    values::put(doc, &cells, key, &stored, &gone)?;
    index.set(row_id, field_id, &stored);
    Ok(())
}

pub(crate) fn add_again(
    doc: &mut AutoCommit,
    block: &BlockId,
    row_id: &RowId,
    field_id: &FieldId,
    added: &Cell,
) -> Result<(), Error> {
    let cells = map(doc, &row(doc, block, row_id)?, CELLS)?;
    values::put_again(doc, &cells, field_id.as_str(), added)
}

fn put_cell(doc: &mut AutoCommit, cells: &ObjId, field: &str, value: &Cell) -> Result<(), Error> {
    if matches!(value, Cell::Options(_) | Cell::Links(_)) {
        return values::put(doc, cells, field, value, &[]);
    }
    values::clear(doc, cells, field)?;
    put_plain(doc, cells, field, value)
}

pub(crate) fn put_plain(
    doc: &mut AutoCommit,
    cells: &ObjId,
    field: &str,
    value: &Cell,
) -> Result<(), Error> {
    let scalar = match value {
        Cell::Options(_) | Cell::Links(_) => return Ok(()),
        Cell::Empty => {
            if doc.get(cells, field)?.is_some() {
                doc.delete(cells, field)?;
            }
            return Ok(());
        }
        Cell::Files(files) => {
            let list = doc.put_object(cells, field, ObjType::List)?;
            for (at, file) in files.iter().enumerate() {
                let entry = doc.insert_object(&list, at, ObjType::Map)?;
                model::put_file(doc, &entry, file)?;
            }
            return Ok(());
        }
        Cell::Id(_) => return Err(Error::WrongKind),
        Cell::Text(text) | Cell::Date(text) => ScalarValue::Str(text.as_str().into()),
        Cell::Number(number) => ScalarValue::F64(*number),
        Cell::Checkbox(ticked) => ScalarValue::Boolean(*ticked),
        Cell::Select(option) => ScalarValue::Str(option.as_str().into()),
        Cell::Agent(worker) => {
            let stored = serde_json::to_string(worker).map_err(|_| Error::WrongKind)?;
            ScalarValue::Str(stored.into())
        }
    };
    doc.put(cells, field, scalar)?;
    Ok(())
}

pub(crate) fn copy(
    from: &AutoCommit,
    from_block: &BlockId,
    to: &mut AutoCommit,
    to_block: &BlockId,
    rows_with: Option<&[(BlockId, template::Kept)]>,
    names: &Names,
) -> Result<(), Error> {
    let source = entry(from, from_block)?;
    let copied = model::insert(to, BLOCKS, to_block.as_str(), &[(KIND, DATABASE)])?;
    let fields = to.put_object(&copied, FIELDS, ObjType::Map)?;
    let rows = to.put_object(&copied, ROWS, ObjType::Map)?;
    let mut linked = HashMap::new();
    let mut numbered = false;
    for field in model::sorted_in(from, &map(from, &source, FIELDS)?) {
        if kind(field.get(KIND)).is_none() {
            continue;
        }
        let text = |key| field.get(key).unwrap_or_default();
        let formula = names.within(text(FORMULA));
        let entry = model::insert_in(
            to,
            &fields,
            &field.id,
            &[
                (NAME, text(NAME)),
                (KIND, text(KIND)),
                (SORT, text(SORT)),
                (FORMULA, &formula),
                (FORMAT, text(FORMAT)),
                (PREFIX, text(PREFIX)),
            ],
        )?;
        let link = field.get(LINK);
        if let Some(link) = link {
            to.put(&entry, LINK, names.of(link))?;
        }
        if let Some(several) = field.get(SEVERAL) {
            to.put(&entry, SEVERAL, several == "true")?;
        }
        if field.get(FROM_APP).is_some() {
            to.put(&entry, FROM_APP, true)?;
        }
        let options = to.put_object(&entry, OPTIONS, ObjType::Map)?;
        let source_options = fields_entry(from, &source, &field.id)
            .and_then(|entry| model::child(from, &entry, OPTIONS));
        for option in source_options.map_or_else(Vec::new, |o| model::sorted_in(from, &o)) {
            let text = |key| option.get(key).unwrap_or_default();
            model::insert_in(
                to,
                &options,
                &option.id,
                &[(NAME, text(NAME)), (COLOR, text(COLOR)), (SORT, text(SORT))],
            )?;
        }
        numbered |= kind(field.get(KIND)) == Some(FieldKind::Id);
        if let (Some(link), Some(tables)) = (link, rows_with)
            && let Some(kept) = template::Kept::of(tables, &BlockId::stored(link))
        {
            linked.insert(field.id.clone(), kept);
        }
    }
    let given = match rows_with {
        Some(_) => numbering::given(from, &source),
        None => numbered.then_some(0),
    };
    if let Some(given) = given {
        to.put(&copied, GIVEN, given)?;
    }
    if rows_with.is_none() {
        return Ok(());
    }
    let shapes = shapes(from, &map(from, &source, FIELDS)?);
    let source_rows = map(from, &source, ROWS)?;
    let number_key = numbering::number_key(from, &source);
    for row in model::sorted_in(from, &source_rows) {
        let sort = row.get(SORT).unwrap_or_default();
        let entry = model::insert_in(to, &rows, &row.id, &[(SORT, sort)])?;
        if let Some(number) = row.get(&number_key).and_then(|number| number.parse().ok()) {
            to.put(&entry, NUMBER, ScalarValue::Uint(number))?;
        }
        let cells_map = to.put_object(&entry, CELLS, ObjType::Map)?;
        for (field, mut cell) in cells(from, &source_rows, &row.id, &shapes) {
            if matches!(cell, Cell::Agent(_)) {
                continue;
            }
            if let (Cell::Links(rows), Some(kept)) = (&mut cell, linked.get(&field)) {
                rows.retain(|row| kept.keeps(row));
                if rows.is_empty() {
                    continue;
                }
            }
            put_cell(to, &cells_map, &field, &cell)?;
        }
    }
    Ok(())
}

pub(crate) struct Relinked {
    pub(crate) changed: bool,
    pub(crate) emptied: bool,
}

pub(crate) fn rename(
    doc: &mut AutoCommit,
    block: &BlockId,
    names: &Names,
) -> Result<Relinked, Error> {
    let source = entry(doc, block)?;
    let fields = map(doc, &source, FIELDS)?;
    let mut changed = false;
    let mut emptied = Vec::new();
    for field in model::sorted_in(doc, &fields) {
        let entry = model::live_in(doc, &fields, &field.id).ok_or(Error::NotFound)?;
        for key in [FORMULA, LINK] {
            let Some(held) = field.get(key) else { continue };
            let new = names.within(held);
            if new != held {
                doc.put(&entry, key, new)?;
                changed = true;
                if key == LINK && !names.keeps_rows(held) {
                    emptied.push(field.id.clone());
                }
            }
        }
    }
    if !emptied.is_empty() {
        let rows = map(doc, &source, ROWS)?;
        for row in model::sorted_in(doc, &rows) {
            let row = model::live_in(doc, &rows, &row.id).ok_or(Error::NotFound)?;
            if let Some(cells) = model::child(doc, &row, CELLS) {
                for field in &emptied {
                    values::clear(doc, &cells, field)?;
                }
            }
        }
    }
    Ok(Relinked {
        changed,
        emptied: !emptied.is_empty(),
    })
}

pub(crate) fn live(doc: &AutoCommit, block: &BlockId) -> Result<Database, Error> {
    read(doc, block)?.ok_or(Error::NotFound)
}

pub(crate) fn read(doc: &AutoCommit, block: &BlockId) -> Result<Option<Database>, Error> {
    let Ok(entry) = entry(doc, block) else {
        return Ok(None);
    };
    Ok(Some(Database {
        name: String::new(),
        fields: listed(doc, &map(doc, &entry, FIELDS)?),
    }))
}

fn listed(doc: &AutoCommit, fields: &ObjId) -> Vec<Field> {
    let entries = model::sorted_in(doc, fields).into_iter();
    entries
        .filter_map(|field| read_field(doc, fields, field))
        .collect()
}

fn read_field(doc: &AutoCommit, fields: &ObjId, field: model::Entry) -> Option<Field> {
    let kind = kind(field.get(KIND))?;
    let options = if kind == FieldKind::Select {
        model::child(doc, &model::child(doc, fields, &field.id)?, OPTIONS)
            .map(|options| {
                model::sorted_in(doc, &options)
                    .into_iter()
                    .map(|option| SelectOption {
                        id: OptionId::stored(&option.id),
                        name: option.get(NAME).unwrap_or_default().to_string(),
                        color: option
                            .get(COLOR)
                            .and_then(|color| color.parse().ok())
                            .unwrap_or_default(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    Some(Field {
        id: FieldId::stored(&field.id),
        name: field.get(NAME).unwrap_or_default().to_string(),
        kind,
        options,
        formula: field.get(FORMULA).unwrap_or_default().to_string(),
        link: field.get(LINK).map(BlockId::stored),
        prefix: field.get(PREFIX).unwrap_or_default().to_string(),
        former: Vec::new(),
        brought: Vec::new(),
        format: field
            .get(FORMAT)
            .and_then(|json| serde_json::from_str(json).ok())
            .unwrap_or_default(),
        several: match kind {
            FieldKind::Link => field.get(SEVERAL) != Some("false"),
            FieldKind::Select => field.get(SEVERAL) == Some("true"),
            _ => false,
        },
        found: field.get(FOUND).is_some(),
    })
}

pub(crate) enum Named<'a> {
    Table(&'a BlockId),
    Field(&'a BlockId, &'a str),
    Row(&'a BlockId, &'a RowId),
}

fn named_formula(fields: &[Field], formula: &str, name: &mut dyn FnMut(Named) -> String) -> String {
    crate::automation::fill(formula, |id| {
        let own = fields.iter().find(|known| known.id.as_str() == id);
        let linked = || {
            let mut tables = fields.iter().filter_map(|known| known.link.as_ref());
            tables.find_map(|table| {
                Some(name(Named::Field(table, id))).filter(|name| !name.is_empty())
            })
        };
        let shown = own.map(|known| known.name.clone()).or_else(linked);
        format!("{{{}}}", shown.as_deref().unwrap_or("#REF!"))
    })
}

pub(crate) fn shown_field(
    doc: &AutoCommit,
    block: &BlockId,
    field: &str,
    name: &mut dyn FnMut(Named) -> String,
) -> Option<String> {
    let fields = read(doc, block).ok()??.fields;
    let field = fields.iter().find(|shown| shown.id.as_str() == field)?;
    let details: Vec<String> = match field.kind {
        FieldKind::Select => field.options.iter().map(|o| o.name.clone()).collect(),
        FieldKind::Link => {
            let table = field.link.iter();
            table.map(|table| name(Named::Table(table))).collect()
        }
        FieldKind::Number => field.format.shown(),
        FieldKind::Formula => {
            let formula = named_formula(&fields, &field.formula, name);
            let formula = Some(formula).filter(|formula| !formula.is_empty());
            formula.into_iter().chain(field.format.shown()).collect()
        }
        _ => Vec::new(),
    };
    let (shown, kind) = (&field.name, kind_label(field.kind));
    Some(if details.is_empty() {
        format!("{shown} ({kind})")
    } else {
        format!("{shown} ({kind}: {})", details.join(", "))
    })
}

fn fields_entry(doc: &AutoCommit, entry: &ObjId, field: &str) -> Option<ObjId> {
    model::child(doc, &model::child(doc, entry, FIELDS)?, field)
}

fn cells(
    doc: &AutoCommit,
    rows: &ObjId,
    row: &str,
    shapes: &HashMap<String, Shape>,
) -> HashMap<String, Cell> {
    #[cfg(test)]
    ROWS_SOUGHT.with(|count| count.set(count.get() + 1));
    let Some(cells) = model::child(doc, rows, row).and_then(|row| model::child(doc, &row, CELLS))
    else {
        return HashMap::new();
    };
    let mut found = Cells::default();
    for item in doc.map_range(&cells, ..) {
        found.take(doc, &cells, shapes, &item);
    }
    found.read(shapes)
}

fn cell(doc: &AutoCommit, kind: FieldKind, item: &MapRangeItem<'_>) -> Option<Cell> {
    Some(match (kind, &item.value) {
        (FieldKind::File, ValueRef::Object(ObjType::List)) => {
            let files: Vec<_> = doc
                .list_range(item.id(), ..MAX_FILES)
                .filter(|item| matches!(item.value, ValueRef::Object(ObjType::Map)))
                .filter_map(|item| model::file(doc, &item.id()))
                .collect();
            return (!files.is_empty()).then_some(Cell::Files(files));
        }
        (kind, ValueRef::Scalar(value)) => match (kind, value) {
            (FieldKind::Text, ScalarValueRef::Str(text)) => Cell::Text(text.to_string()),
            (FieldKind::Number, ScalarValueRef::F64(number)) => Cell::Number(*number),
            (FieldKind::Date, ScalarValueRef::Str(date)) if valid_date(date) => {
                Cell::Date(date.to_string())
            }
            (FieldKind::Checkbox, ScalarValueRef::Boolean(ticked)) => Cell::Checkbox(*ticked),
            (FieldKind::Agent, ScalarValueRef::Str(stored)) => {
                Cell::Agent(serde_json::from_str(stored).ok()?)
            }
            (
                FieldKind::Number | FieldKind::Date | FieldKind::Checkbox,
                ScalarValueRef::Str(text),
            ) => Cell::Text(text.to_string()),
            _ => return None,
        },
        _ => return None,
    })
}
