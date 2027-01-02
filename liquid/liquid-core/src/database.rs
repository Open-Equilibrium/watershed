use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use automerge::iter::{DocItem, DocObjItem, MapRangeItem};
use automerge::legacy::Key;
use automerge::transaction::Transactable;
use automerge::{
    AutoCommit, Change, ChangeHash, ObjId, ObjType, ROOT, ReadDoc, ScalarValue, ScalarValueRef,
    Value, ValueRef,
};
use serde::{Deserialize, Serialize};

use crate::ai_mark::{
    AiMark, Choice, MARK, MarkState, NOT_SORTED, beside_cell, choices, filled, mark_key,
    not_sorted_key,
};
use crate::distinct::Distinct;
use crate::editors::{Credits, EditHead};
use crate::loss::Altered;
use crate::model::{self, BLOCKS, KIND, NAME, SORT, Siblings, WRITTEN};
use crate::numbering::{self, GIVEN, NUMBER, PREFIX};
use crate::outside_row::{Outside, OutsideState, names_each_once};
use crate::row_move::{self, Kept, RowAt};
use crate::row_order::Remembered;
use crate::shown_id::{self, MAX_NUMBER, NumberedId};
use crate::sort_key::{Gone, Ordered, Spot, order};
use crate::template::{self, Names};
use crate::total::Totalled;
use crate::typed_text::exact_number;
use crate::values::{self, Held, Shape};
use crate::{BlockId, Cell, Error, FieldId, FieldKind, OptionId, Place, RowId};

const DATABASE: &str = "database";
pub(crate) const FIELDS: &str = "fields";
pub(crate) const ROWS: &str = "rows";
pub(crate) const CELLS: &str = "cells";
pub(crate) const OUTSIDE: &str = "outside";
pub(crate) const COPY_ORIGIN: &str = "outside:";
const HELD: &str = "held";
pub(crate) const OPTIONS: &str = "options";
const COLOR: &str = "color";
pub(crate) const FORMULA: &str = "formula";
const FORMAT: &str = "format";
pub(crate) const LINK: &str = "link";
pub(crate) const SEVERAL: &str = "several";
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
    pub page_template: Option<crate::PageId>,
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
            .position(|field| field.kind != FieldKind::Id && !field.kind.from_history())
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
    pub brought: Vec<String>,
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
            NumberStyle::Plain | NumberStyle::Address(_) => {}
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
    Address(crate::AddressKind),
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
    pub marks: Vec<(FieldId, AiMark)>,
    pub outside: Option<OutsideState>,
    pub page: bool,
    pub authors: [Option<&'static str>; 2],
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

    pub(crate) fn is_marked(&self, field: &FieldId) -> bool {
        self.marks.iter().any(|(id, _)| id == field)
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
    pub(crate) pending: HashMap<RowId, bool>,
    pub(crate) edits: Option<EditHead>,
    pub(crate) stamp: u64,
    pub(crate) links: u64,
    pub(crate) members: u64,
    pub(crate) unlinked: HashMap<FieldId, Unlinked>,
    ids: Vec<(FieldId, String)>,
    unnumbered: bool,
    pub(crate) values: usize,
    pub(crate) marked: bool,
    pub(crate) gone: Vec<Gone>,
    pub(crate) moved: HashMap<RowId, RowAt>,
    pub(crate) away: HashMap<FieldId, Away>,
    pub(crate) placed: u64,
    pub(crate) changed: HashMap<String, u64>,
    pub(crate) orders: Remembered<Arc<[usize]>>,
    pub(crate) totals: Remembered<Vec<Totalled>>,
    pub(crate) distinct: Vec<(String, Option<Arc<Distinct>>)>,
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
    pub(crate) marks: HashMap<String, AiMark>,
    pub(crate) outside: Option<OutsideState>,
    pub(crate) not_sorted: Vec<(String, String)>,
    pub(crate) written: bool,
    pub(crate) number: Option<u64>,
    pub(crate) kept: Option<Box<Kept>>,
    pub(crate) credits: Credits,
}

impl Ordered for Indexed {
    fn spot(&self) -> Spot<'_> {
        (Some(&self.sort), self.id.as_str())
    }
}

const SAMPLED_ROWS: usize = 64;

pub(crate) const ID_BYTES: usize = 32;

impl Index {
    pub(crate) fn memory(&self) -> usize {
        let step = self.rows.len().div_ceil(SAMPLED_ROWS).max(1);
        let sampled = self.rows.iter().step_by(step).map(Indexed::memory);
        let (count, bytes) = sampled.fold((0, 0), |(count, all), row| (count + 1, all + row));
        let distinct = self.distinct.iter().filter_map(|(_, known)| known.as_ref());
        let distinct: usize = distinct.map(|known| known.memory()).sum();
        let kept = self.orders.memory() + self.totals.memory() + distinct;
        self.rows.len() * bytes / count.max(1) + self.values + kept
    }

    pub(crate) fn read(doc: &AutoCommit, block: &BlockId) -> Result<Self, Error> {
        let entry = entry(doc, block)?;
        let shapes = shapes(doc, &map(doc, &entry, FIELDS)?);
        let rows_map = map(doc, &entry, ROWS)?;
        let number_key = numbering::number_key(doc, &entry);
        let (rows, gone, marked) = Walk::rows(doc, &rows_map, &shapes, &number_key);
        let mut index = Self {
            values: rows.iter().map(Indexed::values).sum(),
            rows,
            gone,
            positions: HashMap::new(),
            pending: HashMap::new(),
            edits: None,
            stamp: stamp(),
            links: stamp(),
            members: stamp(),
            unlinked: HashMap::new(),
            ids: Vec::new(),
            unnumbered: false,
            marked,
            moved: row_move::all_moved(doc, block).into_iter().collect(),
            away: HashMap::new(),
            placed: 0,
            changed: HashMap::new(),
            orders: Remembered::default(),
            totals: Remembered::default(),
            distinct: Vec::new(),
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
        let before = self.rows.len();
        let mut from = before;
        if let Some(edits) = &mut self.edits {
            edits.reread(rows);
        }
        self.stamp = stamp();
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
            self.marked |= stored.as_ref().is_some_and(is_marked);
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
                (Some(&at), Some(read)) if self.rows[at].sort == read.sort => {
                    self.replace(at, read);
                }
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
        for left in self
            .rows
            .extract_if(from.., |row| !self.positions.contains_key(&row.id))
        {
            self.values -= left.values();
        }
        for row in placed.values() {
            self.values += row.values();
            from = from.min(self.spot(row));
        }
        if from < before || !placed.is_empty() {
            self.rows.extend(placed.into_values());
            self.rows[from..].sort_by(order);
            self.reposition(from);
        }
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
        for (field, _) in self.ids.clone() {
            self.renew(field.as_str());
        }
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

    pub(crate) fn row(&self, row: &RowId) -> Option<&Indexed> {
        Some(&self.rows[*self.positions.get(row)?])
    }

    pub(crate) fn cells(&self, row: &RowId) -> Option<&HashMap<String, Cell>> {
        Some(&self.row(row)?.cells)
    }

    pub(crate) fn marks(&self, row: &RowId) -> Option<&HashMap<String, AiMark>> {
        Some(&self.row(row)?.marks)
    }

    pub(crate) fn cell(&self, row: &RowId, field: &FieldId) -> Cell {
        let cell = self.cells(row).and_then(|cells| cells.get(field.as_str()));
        cell.cloned().unwrap_or(Cell::Empty)
    }

    pub(crate) fn chosen_by_others(&self, field: &FieldId) -> HashSet<RowId> {
        let rows = self.rows.iter().filter(|row| row.noted(field));
        rows.map(|row| row.id.clone()).collect()
    }

    pub(crate) fn chosen_by_person(&self, row: &RowId, field: &FieldId) -> bool {
        let row = self.row(row);
        row.is_some_and(|row| row.chosen_by_person(field).is_some())
    }

    pub(crate) fn outside(&self, row: &RowId) -> Option<OutsideState> {
        self.row(row)?.outside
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

    fn place_outside(&mut self, row: &RowId, state: OutsideState) {
        if let Some(&at) = self.positions.get(row) {
            self.rows[at].outside = Some(state);
        }
    }

    fn reposition(&mut self, from: usize) {
        self.stamp = stamp();
        self.placed = self.stamp;
        let mut was = Vec::new();
        for (at, row) in self.rows.iter().enumerate().skip(from) {
            let before = self.positions.insert(row.id.clone(), at);
            if !self.distinct.is_empty() {
                was.push(before);
            }
        }
        for (field, known) in &mut self.distinct {
            let cells = self.rows[from..].iter().map(|row| row.cells.get(field));
            if let Some(known) = known {
                Arc::make_mut(known).place(from, was.iter().copied().zip(cells));
            }
        }
        self.keep_lasting();
    }

    fn keep_lasting(&mut self) {
        let lasts = |known: &Arc<Distinct>| known.lasts();
        self.distinct
            .retain(|(_, known)| known.as_ref().is_none_or(lasts));
        self.drop_outdated();
    }

    fn renew(&mut self, field: &str) {
        self.stamp = stamp();
        self.changed.insert(field.to_owned(), self.stamp);
        self.distinct.retain(|(known, _)| known != field);
        self.drop_outdated();
    }

    pub(crate) fn forget(&mut self, field: &FieldId) {
        self.renew(field.as_str());
        self.changed.remove(field.as_str());
        self.placed = self.stamp;
    }

    fn touch(&mut self, at: usize, field: &str) {
        match self.changed.get_mut(field) {
            Some(changed) => *changed = self.stamp,
            None => drop(self.changed.insert(field.to_owned(), self.stamp)),
        }
        let mut known = self.distinct.iter_mut();
        if let Some((_, Some(known))) = known.find(|(known, _)| known == field) {
            Arc::make_mut(known).set(at, self.rows[at].cells.get(field));
        }
        self.keep_lasting();
    }

    fn replace(&mut self, at: usize, read: Indexed) {
        self.values += read.values();
        let was = std::mem::replace(&mut self.rows[at], read);
        self.values -= was.values();
        let now = &self.rows[at].cells;
        let fields = was.cells.keys().chain(now.keys());
        let changed = fields.filter(|field| was.cells.get(*field) != now.get(*field));
        for field in changed.cloned().collect::<Vec<_>>() {
            self.touch(at, &field);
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
            marks: HashMap::new(),
            outside: None,
            not_sorted: Vec::new(),
            written: false,
            number,
            kept: None,
            credits: Default::default(),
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

    pub(crate) fn place_left(&self, place: &Place<RowId>, moving: &[RowId]) -> Place<RowId> {
        let after = match place {
            Place::After(after) if !self.positions.contains_key(after) => after,
            place => return place.clone(),
        };
        let Some(gone) = self.gone.iter().find(|(_, id)| id == after.as_str()) else {
            return Place::Last;
        };
        let above = self.rows.partition_point(|row| order(row, gone).is_lt());
        let mut staying = self.rows[..above].iter().rev();
        let above = staying.find(|row| !moving.contains(&row.id));
        above.map_or(Place::First, |row| Place::After(row.id.clone()))
    }

    fn move_all(
        &mut self,
        rows: &[RowId],
        place: Place<&RowId>,
    ) -> Result<Vec<(RowId, String)>, Error> {
        let moving: HashSet<&RowId> = rows.iter().collect();
        if moving.len() < rows.len() || rows.iter().any(|row| !self.positions.contains_key(row)) {
            return Err(Error::NotFound);
        }
        let mut staying = self.rows.iter().filter(|row| !moving.contains(&row.id));
        let place = match place {
            Place::Last => staying
                .next_back()
                .map_or(Place::First, |last| Place::After(&last.id)),
            place => place,
        };
        let staying = self.rows.iter().filter(|row| !moving.contains(&row.id));
        let after = |row: &&Indexed| matches!(place, Place::After(after) if row.id != *after);
        let mut near: Vec<Gone> = Vec::new();
        for row in staying.skip_while(after) {
            let (sort, id) = row.spot();
            let usable = crate::sort_key::usable(sort).is_some();
            near.push((row.sort.clone(), id.to_owned()));
            if usable && !matches!(place, Place::After(after) if row.id == *after) {
                break;
            }
        }
        let ids: Vec<&str> = rows.iter().map(RowId::as_str).collect();
        crate::sort_key::spread(&mut near, &self.gone, place.map(RowId::as_str), &ids)?;
        let sorts: HashMap<String, String> =
            near.into_iter().map(|(sort, id)| (id, sort)).collect();
        let mut moved = Vec::with_capacity(rows.len());
        for row in rows {
            let sort = sorts.get(row.as_str()).ok_or(Error::NotFound)?;
            self.rows[self.positions[row]].sort.clone_from(sort);
            moved.push((row.clone(), sort.clone()));
        }
        self.rows.sort_by(order);
        self.reposition(0);
        Ok(moved)
    }

    pub(crate) fn holds(&self, row: &RowId, away: Option<&HashMap<RowId, usize>>) -> bool {
        self.positions.contains_key(row) || away.is_some_and(|away| away.contains_key(row))
    }

    fn remove(&mut self, row: &RowId) {
        if let Some(index) = self.positions.remove(row) {
            let gone = self.rows.remove(index);
            self.values -= gone.values();
            self.reposition(index);
            self.unlinked.retain(|_, known| !known.rows.contains(row));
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
            self.values += cell.held_bytes();
            self.values -= held.map_or(0, Cell::held_bytes);
            let same = held.unwrap_or(&Cell::Empty) == cell;
            self.rows[index].set(field, cell.clone());
            if !same {
                self.touch(index, field.as_str());
            }
        }
    }
}

#[derive(Clone)]
enum Part {
    Rows,
    Row(usize),
    Cells(usize),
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
    ) -> (Vec<Indexed>, Vec<Gone>, bool) {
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
            if let (Some((_, Some(part))), DocItem::Map(item)) = (&within, item) {
                walk.entry(part, &item);
            }
        }
        let mut gone = Vec::new();
        let mut living = Vec::with_capacity(walk.rows.len());
        let marked = walk.rows.iter().any(|(row, _)| is_marked(row));
        for (row, cells) in walk.rows {
            if row.is_live() {
                living.push(Indexed::of(
                    (doc, rows),
                    &row,
                    cells.read(shapes),
                    (shapes, number_key),
                ));
            } else {
                gone.extend(row.gone());
            }
        }
        living.sort_by(order);
        gone.sort_by(order);
        (living, gone, marked)
    }

    fn part(&self, obj: &ObjId) -> Option<Part> {
        let part = self.parts.get(obj)?;
        match part {
            Part::Cells(row) if !self.rows[*row].0.is_live() => None,
            part => Some(part.clone()),
        }
    }

    fn entry(&mut self, part: &Part, item: &MapRangeItem<'a>) {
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
            Part::Row(row) => self.rows[*row].0.take(item),
            Part::Cells(row) => {
                self.rows[*row].1.take(self.doc, self.shapes, item);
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
    fn take(&mut self, doc: &AutoCommit, shapes: &HashMap<String, Shape>, item: &MapRangeItem<'_>) {
        let field = values::field_of(&item.key);
        let Some(shape) = shapes.get(field) else {
            return;
        };
        if shape.holds_values() {
            values::hold(item, &mut self.held);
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
        Self::of(
            (doc, rows),
            row,
            cells(doc, rows, &row.id, shapes),
            (shapes, number_key),
        )
    }

    fn of(
        (doc, rows): (&AutoCommit, &ObjId),
        row: &model::Entry,
        mut cells: HashMap<String, Cell>,
        (shapes, number_key): (&HashMap<String, Shape>, &str),
    ) -> Self {
        Self {
            sort: row.sort().unwrap_or_default().to_string(),
            marks: marks(doc, rows, row, shapes, &mut cells),
            cells,
            id: RowId::stored(&row.id),
            outside: outside_state(row),
            not_sorted: not_sorted(row),
            number: row
                .get(number_key)
                .and_then(|number| number.parse().ok())
                .filter(|number| (1..=MAX_NUMBER).contains(number)),
            written: row.get(WRITTEN) == Some("true"),
            kept: Kept::read(row),
            credits: Credits::read((doc, rows), row),
        }
    }

    fn memory(&self) -> usize {
        let key = size_of::<String>() + ID_BYTES;
        let place = key + size_of::<usize>();
        let cells = self.cells.capacity() * (key + size_of::<Cell>());
        let mark = |mark: &AiMark| key + size_of::<AiMark>() + mark.held_bytes();
        let marks: usize = self.marks.values().map(mark).sum();
        let notes = self.not_sorted.len() * 2 * key;
        size_of::<Self>() + place + ID_BYTES + self.sort.len() + cells + marks + notes
    }

    fn values(&self) -> usize {
        self.cells.values().map(Cell::held_bytes).sum()
    }

    pub(crate) fn chosen_by_person(&self, field: &FieldId) -> Option<&Cell> {
        let cell = self.cells.get(field.as_str())?;
        let own = !self.marks.contains_key(field.as_str()) && !self.noted(field);
        own.then_some(cell)
    }

    fn noted(&self, field: &FieldId) -> bool {
        let choices = self.cells.get(field.as_str()).map(choices);
        choices.is_some_and(|choices| {
            let mut notes = self.not_sorted.iter();
            notes.any(|(of, choice)| of == field.as_str() && choices.contains(&choice.as_str()))
        })
    }

    pub(crate) fn by_ai(&self, field: &FieldId) -> Vec<String> {
        let Some(cell) = self.cells.get(field.as_str()) else {
            return Vec::new();
        };
        let filled = self.marks.contains_key(field.as_str());
        let noted = |choice: &str| {
            let mut notes = self.not_sorted.iter();
            notes.any(|(of, known)| of == field.as_str() && known == choice)
        };
        let made = choices(cell).into_iter();
        made.filter(|choice| filled || noted(choice))
            .map(str::to_owned)
            .collect()
    }

    fn note(
        &mut self,
        doc: &mut AutoCommit,
        entry: &ObjId,
        field_id: &FieldId,
        (stays, new): (&[&str], &[&str]),
    ) -> Result<(), Error> {
        let field = field_id.as_str();
        let mut known = Vec::new();
        for (of, choice) in std::mem::take(&mut self.not_sorted) {
            if of != field || stays.contains(&choice.as_str()) || new.contains(&choice.as_str()) {
                known.push((of, choice));
            } else {
                drop_key(doc, entry, &not_sorted_key(field, &choice))?;
            }
        }
        for choice in new {
            let key = not_sorted_key(field, choice);
            drop_key(doc, entry, &key)?;
            doc.put(entry, key, "1")?;
            let note = (field.to_owned(), (*choice).to_owned());
            if !known.contains(&note) {
                known.push(note);
            }
        }
        self.not_sorted = known;
        Ok(())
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
        self.marks.remove(field.as_str());
        if value == Cell::Empty {
            self.cells.remove(field.as_str());
        } else {
            self.cells.insert(field.to_string(), value);
        }
    }
}

pub(crate) fn kind_label(kind: FieldKind) -> String {
    match kind {
        FieldKind::Id => return "ID".into(),
        FieldKind::CreatedTime => return "Created time".into(),
        FieldKind::CreatedBy => return "Created by".into(),
        FieldKind::EditedTime => return "Last edited time".into(),
        FieldKind::EditedBy => return "Last edited by".into(),
        _ => {}
    }
    let (first, rest) = kind.word().split_at(1);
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

pub(crate) fn any_rows(doc: &AutoCommit, block: &BlockId) -> Vec<(RowId, ObjId)> {
    let rows = any_entry(doc, block).and_then(|entry| model::child(doc, &entry, ROWS));
    rows.map_or_else(Vec::new, |rows| {
        doc.map_range(&rows, ..)
            .map(|row| (RowId::stored(&row.key), row.id()))
            .collect()
    })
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

pub(crate) fn is_single(doc: &AutoCommit, entry: &ObjId) -> bool {
    let kind = model::string(doc, entry, KIND).and_then(|kind| FieldKind::of(&kind));
    kind.is_none_or(|kind| !holds_several(doc, entry, kind))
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
    crate::tab::keep(doc, &entry, block.as_str())?;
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
            .any(|field| field.get(KIND).and_then(FieldKind::of) == Some(FieldKind::Agent))
    {
        return Err(Error::TooMany);
    }
    let sort = siblings.key(place.map(|after| after.as_str()))?;
    let entry = insert_new(
        doc,
        fields,
        field.as_str(),
        &[(NAME, name), (KIND, kind.word()), (SORT, &sort)],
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
    (change, rows): (&crate::FieldChange, &[crate::RowChange]),
) -> Result<(), Error> {
    let id = &change.field;
    let given = match change.kind {
        FieldKind::File | FieldKind::Link => true,
        FieldKind::Formula | FieldKind::Button => !change.added,
        kind => convertible(kind) || kind.from_history() && !change.added,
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
            replace_kind(doc, index, block, id, (to, rows))?;
        }
        rename_field(doc, block, id, &change.name)?;
    }
    let address = change.format.address().is_some();
    match change.kind {
        FieldKind::Number => set_format(doc, block, id, &change.format)?,
        FieldKind::Text if address => set_format(doc, block, id, &change.format)?,
        _ => {
            let (entry, _) = field(doc, block, id)?;
            drop_address(doc, &entry)?;
        }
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
    ((to, several), written): ((FieldKind, bool), &[crate::RowChange]),
) -> Result<(), Error> {
    let (field_entry, _) = field(doc, block, id)?;
    let written = written.iter().filter_map(|row| {
        let (_, cell) = row.cells.iter().find(|(field, _)| field == id)?;
        Some((&row.row, cell))
    });
    let written: HashMap<&RowId, &Cell> = written.collect();
    let dropped =
        |row: &Indexed| row.cells.contains_key(id.as_str()) && !written.contains_key(&row.id);
    if doc.get(&field_entry, FOUND)?.is_none() && index.rows.iter().any(dropped) {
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
    index.renew(id.as_str());
    for row in &mut index.rows {
        let entry = model::child(doc, &rows, row.id.as_str()).ok_or(Error::NotFound)?;
        drop_key(doc, &entry, &mark_key(id))?;
        let held = row.cells.get(id.as_str());
        let held = held.and_then(words);
        let stays = written
            .get(&row.id)
            .filter(|now| held.is_some() && held == words(now));
        if let Some(cell) = stays {
            row.set(id, (*cell).clone());
            continue;
        }
        let before = doc.pending_ops();
        put_cell(doc, &map(doc, &entry, CELLS)?, id.as_str(), &Cell::Empty)?;
        if doc.pending_ops() > before {
            index.pending.entry(row.id.clone()).or_default();
        }
        row.note(doc, &entry, id, (&[], &[]))?;
        row.set(id, Cell::Empty);
    }
    index.values = index.rows.iter().map(Indexed::values).sum();
    Ok(doc.put(&field_entry, KIND, to.word())?)
}

fn words(cell: &Cell) -> Option<&str> {
    match cell {
        Cell::Text(text) | Cell::Date(text) => Some(text),
        _ => None,
    }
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
    let kind = model::string(doc, &entry, KIND)
        .and_then(|kind| FieldKind::of(&kind))
        .ok_or(Error::NotFound)?;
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
    let address = format.address().is_some();
    if !match kind {
        FieldKind::Number | FieldKind::Formula => !address,
        FieldKind::Text => address,
        _ => false,
    } {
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

fn format_of(doc: &AutoCommit, entry: &ObjId) -> NumberFormat {
    let json = model::string(doc, entry, FORMAT);
    let format = json.and_then(|json| serde_json::from_str(&json).ok());
    format.unwrap_or_default()
}

fn drop_address(doc: &mut AutoCommit, entry: &ObjId) -> Result<bool, Error> {
    let address = format_of(doc, entry).address().is_some();
    if address {
        doc.delete(entry, FORMAT)?;
    }
    Ok(address)
}

pub(crate) fn set_address(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    field_id: &FieldId,
    address: crate::AddressKind,
) -> Result<(), Error> {
    let (entry, from) = field(doc, block, field_id)?;
    if from != FieldKind::Text {
        set_kind(doc, index, block, field_id, (FieldKind::Text, false))?;
    } else if format_of(doc, &entry).address() == Some(address) {
        return Err(Error::NoChange);
    }
    set_format(doc, block, field_id, &NumberFormat::of_address(address))
}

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
    let plain = drop_address(doc, &field_entry)?;
    if from == to {
        return if plain { Ok(()) } else { Err(Error::NoChange) };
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
    doc.put(&field_entry, KIND, to.word())?;
    if to == FieldKind::Select {
        doc.put(&field_entry, SEVERAL, several)?;
    }
    for name in fresh {
        let option = add_option(doc, block, field_id, &name, (by_name.len() % 10) as u8)?;
        by_name.insert(name, option.to_string());
    }
    let shape = shape(doc, block, field_id)?;
    index.renew(key);
    for row in &mut index.rows {
        let noted = row.noted(field_id);
        let entry = model::child(doc, &rows, row.id.as_str()).ok_or(Error::NotFound)?;
        let cells = map(doc, &entry, CELLS)?;
        let cell = row.cells.get(key).cloned().unwrap_or(Cell::Empty);
        let before = doc.pending_ops();
        if from == FieldKind::Select {
            values::clear(doc, &cells, key)?;
        }
        let hidden = values::stored(doc, &cells, key).into_iter();
        let hidden: Vec<String> = hidden.map(|(_, id)| id).collect();
        let text = display(&cell, &names);
        let mut converted = if several {
            let chosen = values::split_names(&text).into_iter();
            shape.cell(
                chosen
                    .filter_map(|name| by_name.get(&name).cloned())
                    .collect(),
            )
        } else {
            converted(&cell, &text, to, &by_name)
        };
        if to == FieldKind::Select {
            values::put(doc, &cells, key, &converted, &hidden)?;
        } else {
            put_plain(doc, &cells, key, &converted)?;
        }
        if doc.pending_ops() > before {
            index.pending.entry(row.id.clone()).or_default();
        }
        if noted {
            let hidden: Vec<&str> = hidden.iter().map(String::as_str).collect();
            row.note(doc, &entry, field_id, (&hidden, &choices(&converted)))?;
        }
        if to == FieldKind::Select && !hidden.is_empty() {
            let stored = values::stored(doc, &cells, key).into_iter();
            converted = shape.cell(stored.map(|(_, id)| id).collect());
        }
        if cell != Cell::Empty || converted != Cell::Empty {
            drop_key(doc, &entry, &mark_key(field_id))?;
            row.set(field_id, converted);
        }
    }
    index.values = index.rows.iter().map(Indexed::values).sum();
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
    least: usize,
    (start, limit): (usize, usize),
) -> Result<Surplus, Error> {
    if !Shape::of(database.field(field)?).holds_values() {
        return Err(Error::WrongKind);
    }
    let fields: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
    let rows = index.rows.iter();
    let crowded: Vec<&Indexed> = rows
        .filter(|row| kept(row, field, live).len() >= least)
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
                set_cell(
                    doc,
                    index,
                    block,
                    &row,
                    rest,
                    &Cell::Text(others),
                    (false, &[]),
                )?;
            }
            set_cell(doc, index, block, &row, field_id, &first, (false, &[]))?;
        }
    }
    let pending = std::mem::take(&mut index.pending);
    *index = Index::read(doc, block)?;
    index.pending = pending;
    Ok(())
}

fn plain_number(text: &str) -> Option<String> {
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let digits = whole.strip_prefix('-').unwrap_or(whole);
    if let Some((first, groups)) = digits.split_once(',')
        && (!matches!(first.len(), 1..=3) || groups.split(',').any(|group| group.len() != 3))
    {
        return None;
    }
    let whole = whole.replace(',', "");
    let part = part.trim_end_matches('0');
    Some(if part.is_empty() {
        whole
    } else {
        format!("{whole}.{part}")
    })
}

fn altered_text(cell: &Cell, text: &str, to: FieldKind) -> Option<String> {
    match (cell, converted(cell, text, to, &HashMap::new())) {
        (Cell::Number(_) | Cell::Checkbox(_), Cell::Number(_)) => None,
        (_, Cell::Number(number)) => {
            let number = number.to_string();
            (plain_number(text.trim()).as_ref() != Some(&number)).then_some(number)
        }
        (Cell::Number(number), Cell::Checkbox(_)) => {
            (*number != 0.0 && *number != 1.0).then(|| "checked".into())
        }
        _ => None,
    }
}

pub(crate) fn altered(
    doc: &AutoCommit,
    index: &Index,
    block: &BlockId,
    field_id: &FieldId,
    (to, several): (FieldKind, bool),
) -> Result<Vec<Altered>, Error> {
    let (field_entry, from) = field(doc, block, field_id)?;
    if !convertible(from) || !convertible(to) || from == to {
        return Ok(Vec::new());
    }
    let (names, by_name) = option_names(doc, &field_entry);
    let key = field_id.as_str();
    let mut places = HashMap::new();
    if several {
        let cells = index.rows.iter().filter_map(|row| row.cells.get(key));
        let Ok(fresh) = fresh_options(cells, &names, &by_name, several) else {
            return Ok(Vec::new());
        };
        let options = map(doc, &field_entry, OPTIONS)?;
        let known = model::sorted_in(doc, &options).into_iter();
        let known = known.map(|option| option.get(NAME).unwrap_or_default().to_owned());
        places.extend(known.chain(fresh).enumerate().map(|(at, name)| (name, at)));
    }
    let mut found = Vec::new();
    for row in &index.rows {
        let Some(cell) = row.cells.get(key) else {
            continue;
        };
        let text = display(cell, &names);
        let held = values::ids(cell);
        let named: Vec<&str> = held
            .iter()
            .filter_map(|id| names.get(*id))
            .map(String::as_str)
            .collect();
        let (from, to) = if named.contains(&"") {
            (values::join_names(crate::loss::named(named)), text)
        } else {
            let altered = if several {
                let mut chosen = values::split_names(&text);
                chosen.sort_by_key(|name| places.get(name));
                let read = values::join_names(chosen.iter().map(String::as_str));
                (read != text).then_some(read)
            } else {
                altered_text(cell, &text, to)
            };
            match altered {
                Some(altered) => (text, altered),
                None => continue,
            }
        };
        found.push(Altered {
            row: row.id.clone(),
            held: held.into_iter().map(str::to_owned).collect(),
            from,
            to,
        });
    }
    Ok(found)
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

pub(crate) fn options_of(
    doc: &AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
) -> Result<Vec<SelectOption>, Error> {
    Ok(options_in(doc, &field(doc, block, field_id)?.0))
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
        (FieldKind::Number, _) => match exact_number(trimmed) {
            _ if trimmed.is_empty() => Cell::Empty,
            Some(number) => Cell::Number(number),
            None => kept(),
        },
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
    let rows = map(doc, &entry(doc, block)?, ROWS)?;
    let mut held = Vec::new();
    for (row, _) in index.entries() {
        let entry = model::child(doc, &rows, row.as_str()).ok_or(Error::NotFound)?;
        let cells = map(doc, &entry, CELLS)?;
        let key = field_id.as_str();
        let options = values::stored(doc, &cells, key);
        if options.iter().any(|(_, id)| id == option.as_str()) {
            values::take_out(doc, &cells, key, |id| id != option.as_str())?;
            drop_key(
                doc,
                &entry,
                &not_sorted_key(field_id.as_str(), option.as_str()),
            )?;
            let key = mark_key(field_id);
            let mark = model::string(doc, &entry, &key);
            if mark.and_then(|mark| filled(&mark)) == Some(Choice::Option(option.clone())) {
                drop_key(doc, &entry, &key)?;
            }
            held.push(row.clone());
        }
    }
    index.reread(doc, block, &held)?;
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
    index.pending.insert(row.clone(), true);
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

pub(crate) fn move_rows(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    (rows, place): (&[RowId], Place<&RowId>),
) -> Result<(), Error> {
    for (id, sort) in index.move_all(rows, place)? {
        let entry = row(doc, block, &id)?;
        doc.put(&entry, SORT, sort)?;
    }
    Ok(())
}

pub(crate) fn remove_rows(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    rows: &[RowId],
) -> Result<(), Error> {
    if let [row] = rows {
        return remove_row(doc, index, block, row);
    }
    for id in rows {
        let entry = row(doc, block, id)?;
        model::mark_deleted(doc, &entry)?;
    }
    index.unlinked.clear();
    index.reread(doc, block, rows)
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

pub(crate) fn keep_row(doc: &mut AutoCommit, block: &BlockId, row_id: &RowId) -> Result<(), Error> {
    let entry = row(doc, block, row_id)?;
    doc.delete(&entry, model::DELETED)?;
    Ok(doc.put(&entry, model::DELETED, false)?)
}

pub(crate) fn any_indexed(
    doc: &AutoCommit,
    block: &BlockId,
    row: &RowId,
    fields: &[Field],
) -> Option<Indexed> {
    let entry = any_entry(doc, block)?;
    let shapes = any_shapes(doc, &entry, fields)?;
    let rows = model::child(doc, &entry, ROWS)?;
    let stored = model::entry_in(doc, &rows, row.as_str())?;
    Some(Indexed::read(doc, &rows, &stored, &shapes, ""))
}

fn any_shapes(doc: &AutoCommit, entry: &ObjId, fields: &[Field]) -> Option<HashMap<String, Shape>> {
    let known = model::child(doc, entry, FIELDS)?;
    let shape = |field: &Field| {
        let then = model::entry_in(doc, &known, field.id.as_str())
            .and_then(|entry| read_field(doc, &known, entry));
        Shape::of(&match then {
            Some(then) => Field {
                kind: field.kind,
                several: field.several,
                ..then
            },
            None => field.clone(),
        })
    };
    let shapes = fields
        .iter()
        .map(|field| (field.id.to_string(), shape(field)));
    Some(shapes.collect())
}

pub(crate) fn any_cell(
    doc: &AutoCommit,
    block: &BlockId,
    row: &RowId,
    field: &Field,
) -> Option<Cell> {
    let entry = any_entry(doc, block)?;
    let shapes = any_shapes(doc, &entry, std::slice::from_ref(field))?;
    let rows = model::child(doc, &entry, ROWS)?;
    cells(doc, &rows, row.as_str(), &shapes).remove(field.id.as_str())
}

pub(crate) fn any_value(
    doc: &AutoCommit,
    block: &BlockId,
    field: &FieldId,
    cell: &Cell,
) -> (String, String) {
    let entry = any_entry(doc, block).and_then(|entry| fields_entry(doc, &entry, field.as_str()));
    let name = |entry: &ObjId| model::string(doc, entry, NAME);
    let options = (entry.as_ref()).and_then(|entry| model::child(doc, entry, OPTIONS));
    let option = |id: &str| name(&model::child(doc, options.as_ref()?, id)?);
    let text = match cell {
        Cell::Select(_) | Cell::Options(_) => {
            let names: Vec<String> = values::ids(cell).into_iter().filter_map(option).collect();
            values::join_names(names.iter().map(String::as_str))
        }
        Cell::Checkbox(checked) => if *checked { "yes" } else { "no" }.into(),
        cell => cell.plain_text(),
    };
    (entry.as_ref().and_then(name).unwrap_or_default(), text)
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

pub(crate) struct RowValues<'a> {
    doc: &'a AutoCommit,
    rows: ObjId,
    pub fields: HashMap<String, Shape>,
}

impl RowValues<'_> {
    pub fn live_values(&self, row: &RowId) -> HashMap<String, Cell> {
        model::live_in(self.doc, &self.rows, row.as_str())
            .map_or_else(HashMap::new, |_| self.get(row))
    }

    pub fn live_rows(&self) -> impl Iterator<Item = RowId> {
        self.doc
            .map_range(&self.rows, ..)
            .filter(|item| !model::deleted(self.doc, &item.id()))
            .map(|item| RowId::stored(&item.key))
    }

    pub fn get(&self, row: &RowId) -> HashMap<String, Cell> {
        cells(self.doc, &self.rows, row.as_str(), &self.fields)
    }
}

pub(crate) fn row_values<'a>(doc: &'a AutoCommit, block: &BlockId) -> Result<RowValues<'a>, Error> {
    let entry = entry(doc, block)?;
    let fields = shapes(doc, &map(doc, &entry, FIELDS)?);
    let rows = map(doc, &entry, ROWS)?;
    Ok(RowValues { doc, rows, fields })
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

pub(crate) fn date_shape(date: &str) -> bool {
    let bytes = date.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(at, byte)| at == 4 || at == 7 || byte.is_ascii_digit())
}

pub(crate) fn valid_date(date: &str) -> bool {
    if date.len() > 10 {
        return crate::zone::instant(date).is_some();
    }
    if !date_shape(date) {
        return false;
    }
    let (year, month, of_month) = crate::database_query::civil(date);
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
        (kind, _) if kind == FieldKind::Id || kind.from_history() => return Err(Error::WrongKind),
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
    (by_person, gone): (bool, &[String]),
) -> Result<(), Error> {
    let cells = index.cells(row_id).ok_or(Error::NotFound)?;
    let held = cells.get(field_id.as_str()).map_or(0, values::count);
    check_cell(doc, block, field_id, value, held.saturating_sub(gone.len()))?;
    write_cell(
        doc,
        index,
        block,
        row_id,
        field_id,
        value,
        (by_person, gone),
    )
}

pub(crate) fn carry_cell(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row: &RowId,
    field: &FieldId,
    value: &Cell,
    (by_ai, mark): (&[String], Option<&AiMark>),
) -> Result<(), Error> {
    if let Cell::Agent(worker) = value {
        return set_worker(doc, index, block, row, field, worker);
    }
    set_cell(doc, index, block, row, field, value, (true, &[]))?;
    keep_writer(doc, index, (block, row, field), (by_ai, mark))
}

pub(crate) fn keep_writer(
    doc: &mut AutoCommit,
    index: &mut Index,
    (block, row, field): (&BlockId, &RowId, &FieldId),
    (by_ai, mark): (&[String], Option<&AiMark>),
) -> Result<(), Error> {
    let entry = self::row(doc, block, row)?;
    if let Some(&at) = index.positions.get(row) {
        let by_ai: Vec<&str> = by_ai.iter().map(String::as_str).collect();
        index.rows[at].note(doc, &entry, field, (&[], &by_ai))?;
    }
    match mark {
        Some(mark) => set_mark(doc, index, block, row, field, mark),
        None => Ok(()),
    }
}

pub(crate) fn clear_open_marks(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row: &RowId,
) -> Result<(), Error> {
    let marks = index.marks(row).into_iter().flatten();
    let open: Vec<FieldId> = marks
        .filter(|(_, mark)| mark.open())
        .map(|(field, _)| FieldId::stored(field))
        .collect();
    for field in open {
        clear_mark(doc, index, block, row, &field)?;
    }
    Ok(())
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
    write_cell(doc, index, block, row_id, field_id, &cell, (false, &[]))
}

fn write_cell(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    field_id: &FieldId,
    value: &Cell,
    (by_person, gone): (bool, &[String]),
) -> Result<(), Error> {
    let (field_entry, kind) = field(doc, block, field_id)?;
    let entry = row(doc, block, row_id)?;
    let cells = map(doc, &entry, CELLS)?;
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
        let place = (&entry, &cells, row_id, field_id);
        let (parts, several) = values::found(doc, &cells, key);
        let keyed = parts || values::holds_values(kind);
        return write_one(doc, index, place, &stored, (by_person, keyed, several));
    }
    let was = index.cell(row_id, field_id);
    let same = was == stored;
    let before = doc.pending_ops();
    let shown = put_values(doc, &field_entry, &cells, key, stored, kind, gone)?;
    if doc.pending_ops() > before {
        index.pending.entry(row_id.clone()).or_default();
    }
    if same && !by_person {
        return Ok(());
    }
    let place = (&entry, row_id, field_id);
    note_writer(doc, index, place, (&was, &shown), (by_person, true))?;
    index.set(row_id, field_id, &shown);
    Ok(())
}

pub(crate) fn write_one(
    doc: &mut AutoCommit,
    index: &mut Index,
    (entry, cells, row, field): (&ObjId, &ObjId, &RowId, &FieldId),
    stored: &Cell,
    (by_person, keyed, several): (bool, bool, bool),
) -> Result<(), Error> {
    let key = field.as_str();
    let before = doc.pending_ops();
    let was = index.cell(row, field);
    let same = was == *stored;
    if same && by_person && matches!(stored, Cell::Date(_)) {
        drop_key(doc, cells, key)?;
    } else if same && !by_person && *stored != Cell::Empty {
        return Ok(());
    }
    let confirms = same && by_person && !index.chosen_by_person(row, field);
    let settles = (by_person || !same) && several;
    if confirms || settles {
        drop_key(doc, cells, key)?;
    }
    if let Cell::Select(option) = stored
        && (!same || confirms || values::stored(doc, cells, key).len() > 1)
    {
        drop_key(doc, cells, &format!("{key}/{option}"))?;
    }
    if keyed {
        put_cell(doc, cells, key, stored)?;
    } else {
        put_plain(doc, cells, key, stored)?;
    }
    if doc.pending_ops() > before {
        index.pending.entry(row.clone()).or_default();
    }
    if same && !by_person {
        return Ok(());
    }
    note_writer(
        doc,
        index,
        (entry, row, field),
        (&was, stored),
        (by_person, false),
    )?;
    index.set(row, field, stored);
    Ok(())
}

fn put_values(
    doc: &mut AutoCommit,
    field: &ObjId,
    cells: &ObjId,
    key: &str,
    stored: Cell,
    kind: FieldKind,
    gone: &[String],
) -> Result<Cell, Error> {
    if kind == FieldKind::Link {
        values::put(doc, cells, key, &stored, gone)?;
        let held = values::stored(doc, cells, key);
        let held: Vec<&String> = held.iter().map(|(_, id)| id).collect();
        return Ok(values::holding(kind, true, &held));
    }
    let options = map(doc, field, OPTIONS)?;
    let held = values::stored(doc, cells, key).into_iter();
    let gone: Vec<String> = held
        .map(|(_, id)| id)
        .filter(|id| model::live_in(doc, &options, id).is_none())
        .collect();
    values::put(doc, cells, key, &stored, &gone)?;
    Ok(stored)
}

fn note_writer(
    doc: &mut AutoCommit,
    index: &mut Index,
    (entry, row_id, field_id): (&ObjId, &RowId, &FieldId),
    (was, stored): (&Cell, &Cell),
    (by_person, several): (bool, bool),
) -> Result<(), Error> {
    let Some(&at) = index.positions.get(row_id) else {
        return Ok(());
    };
    if index.marked {
        drop_key(doc, entry, &mark_key(field_id))?;
    }
    let held = match was {
        Cell::Text(_) | Cell::Number(_) | Cell::Date(_) => Vec::new(),
        was => choices(was),
    };
    let stored = choices(stored).into_iter();
    let (stays, new): (Vec<_>, Vec<_>) = stored.partition(|choice| held.contains(choice));
    let stays = if several || !by_person {
        stays
    } else {
        Vec::new()
    };
    let new = if by_person { Vec::new() } else { new };
    index.rows[at].note(doc, entry, field_id, (&stays, &new))
}

pub(crate) fn drop_key(doc: &mut AutoCommit, entry: &ObjId, key: &str) -> Result<(), Error> {
    if doc.get(entry, key)?.is_some() {
        doc.delete(entry, key)?;
    }
    Ok(())
}

fn is_marked(row: &model::Entry) -> bool {
    row.under(MARK).next().is_some()
}

fn put_mark(
    doc: &mut AutoCommit,
    row: &ObjId,
    field: &FieldId,
    mark: &AiMark,
) -> Result<(), Error> {
    let stored = serde_json::to_string(mark).map_err(|_| Error::WrongKind)?;
    doc.put(row, mark_key(field), stored)?;
    Ok(())
}

pub(crate) fn set_mark(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    field_id: &FieldId,
    mark: &AiMark,
) -> Result<(), Error> {
    let entry = row(doc, block, row_id)?;
    put_mark(doc, &entry, field_id, mark)?;
    index.marked = true;
    if let Some(&at) = index.positions.get(row_id) {
        let row = &mut index.rows[at];
        row.marks.insert(field_id.to_string(), mark.clone());
    }
    Ok(())
}

fn waits_in(
    doc: &AutoCommit,
    block: &BlockId,
    only: Option<&[RowId]>,
) -> Result<Vec<(ObjId, String, String)>, Error> {
    let Ok(table) = entry(doc, block) else {
        return Ok(Vec::new());
    };
    let rows = map(doc, &table, ROWS)?;
    let entry = |row: &RowId| model::entry_in(doc, &rows, row.as_str());
    let listed: Vec<model::Entry> = match only {
        Some(only) => only.iter().filter_map(entry).collect(),
        None => model::sorted_in(doc, &rows),
    };
    let mut waits = Vec::new();
    for listed in &listed {
        let Some(row) = model::live_in(doc, &rows, &listed.id) else {
            continue;
        };
        for (field, stored) in listed.under(MARK) {
            let mark = serde_json::from_str::<AiMark>(stored);
            if mark.is_ok_and(|mark| mark.waits()) {
                waits.push((row.clone(), format!("{MARK}{field}"), stored.to_owned()));
            }
        }
    }
    Ok(waits)
}

pub(crate) fn writes_marks(changes: &[Change]) -> bool {
    let mut written = changes.iter().flat_map(|change| change.decode().operations);
    written.any(|operation| matches!(operation.key, Key::Map(key) if key.starts_with(MARK)))
}

fn is_empty(doc: &AutoCommit, row: &ObjId, mark: &str) -> bool {
    let field = beside_cell(mark);
    map(doc, row, CELLS).is_ok_and(|cells| {
        let mut keys = doc.keys(&cells);
        !keys.any(|key| Some(values::field_of(&key)) == field)
    })
}

pub(crate) struct Waiting(HashSet<(ObjId, String, String)>);

impl Waiting {
    pub(crate) fn of(
        doc: &AutoCommit,
        block: &BlockId,
        only: Option<&[RowId]>,
    ) -> Result<Self, Error> {
        let mut waits = waits_in(doc, block, only)?;
        waits.retain(|(row, key, _)| is_empty(doc, row, key));
        Ok(Self(waits.into_iter().collect()))
    }

    pub(crate) fn drop_others(
        &self,
        doc: &mut AutoCommit,
        block: &BlockId,
        only: Option<&[RowId]>,
    ) -> Result<(), Error> {
        for wait in waits_in(doc, block, only)? {
            if !self.0.contains(&wait) || !is_empty(doc, &wait.0, &wait.1) {
                doc.delete(&wait.0, wait.1)?;
            }
        }
        Ok(())
    }
}

pub(crate) fn clear_mark(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    field_id: &FieldId,
) -> Result<(), Error> {
    let entry = row(doc, block, row_id)?;
    doc.delete(&entry, mark_key(field_id))?;
    if let Some(&at) = index.positions.get(row_id) {
        index.rows[at].marks.remove(field_id.as_str());
    }
    Ok(())
}

pub(crate) fn add_again(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    field_id: &FieldId,
    added: &Cell,
) -> Result<(), Error> {
    let cells = map(doc, &row(doc, block, row_id)?, CELLS)?;
    values::put_again(doc, &cells, field_id.as_str(), added)?;
    index.pending.entry(row_id.clone()).or_default();
    Ok(())
}

fn put_cell(doc: &mut AutoCommit, cells: &ObjId, field: &str, value: &Cell) -> Result<(), Error> {
    if matches!(value, Cell::Select(_) | Cell::Options(_) | Cell::Links(_)) {
        return values::put(doc, cells, field, value, &[]);
    }
    values::clear(doc, cells, field)?;
    put_plain(doc, cells, field, value)
}

fn put_plain(doc: &mut AutoCommit, cells: &ObjId, field: &str, value: &Cell) -> Result<(), Error> {
    let scalar = match value {
        Cell::Select(_) | Cell::Options(_) | Cell::Links(_) => return Ok(()),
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
    if let Some(template) = crate::page_template::setting(from, from_block) {
        crate::page_template::set(to, to_block, &template)?;
    }
    let tabs = crate::tab::begin(to, &copied)?;
    if let Some(original) = model::child(from, &source, crate::tab::TABS) {
        crate::patch::copy(from, &original, to, &tabs, names)?;
    }
    crate::tab::keep(to, &copied, to_block.as_str())?;
    let fields = to.put_object(&copied, FIELDS, ObjType::Map)?;
    let rows = to.put_object(&copied, ROWS, ObjType::Map)?;
    let mut linked = HashMap::new();
    let mut numbered = false;
    for field in model::sorted_in(from, &map(from, &source, FIELDS)?) {
        if field.get(KIND).and_then(FieldKind::of).is_none() {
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
        numbered |= field.get(KIND).and_then(FieldKind::of) == Some(FieldKind::Id);
        if let (Some(link), Some(tables)) = (link, rows_with)
            && let Some(kept) = template::Kept::of(tables, &BlockId::stored(link))
        {
            linked.insert(field.id.clone(), (link == from_block.as_str(), kept));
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
        if row.get(HELD).is_some() {
            continue;
        }
        let sort = row.get(SORT).unwrap_or_default();
        let entry = model::insert_in(to, &rows, &row.id, &[(SORT, sort)])?;
        if let Some(number) = row.get(&number_key).and_then(|number| number.parse().ok()) {
            to.put(&entry, NUMBER, ScalarValue::Uint(number))?;
        }
        let cells_map = to.put_object(&entry, CELLS, ObjType::Map)?;
        let mut held = cells(from, &source_rows, &row.id, &shapes);
        let marks = marks(from, &source_rows, &row, &shapes, &mut held);
        for (field, mut cell) in held {
            if matches!(cell, Cell::Agent(_)) {
                continue;
            }
            if let (Cell::Links(rows), Some(&(own, kept))) = (&mut cell, linked.get(&field)) {
                rows.retain(|row| kept.keeps(row));
                if own {
                    for row in rows.iter() {
                        if let Some(redirect) = row_move::moved(from, from_block, row) {
                            let (table, id) = redirect.to;
                            let table = BlockId::stored(&names.of(table.as_str()));
                            let link = row_move::Moved::link((table, id));
                            row_move::point(to, to_block, row, &link)?;
                        }
                    }
                }
                if rows.is_empty() {
                    continue;
                }
            }
            put_cell(to, &cells_map, &field, &cell)?;
            if matches!(cell, Cell::Date(_)) {
                let (row, field) = (RowId::stored(&row.id), FieldId::stored(&field));
                if crate::due::direct(from, from_block, &row, &field).is_some() {
                    crate::due::carry(to, &entry, &field, true)?;
                }
            }
        }
        for (field, mark) in marks.iter().filter(|(_, mark)| !mark.open()) {
            put_mark(to, &entry, &FieldId::stored(field), mark)?;
        }
        for (field, choice) in not_sorted(&row) {
            to.put(&entry, not_sorted_key(&field, &choice), "1")?;
        }
        if let Some(outside) = origin(&row) {
            to.put(&entry, OUTSIDE, outside)?;
        }
    }
    Ok(())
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
        page_template: crate::page_template::setting(doc, block),
    }))
}

fn listed(doc: &AutoCommit, fields: &ObjId) -> Vec<Field> {
    let entries = model::sorted_in(doc, fields).into_iter();
    entries
        .filter_map(|field| read_field(doc, fields, field))
        .collect()
}

fn options_in(doc: &AutoCommit, field: &ObjId) -> Vec<SelectOption> {
    let options = model::child(doc, field, OPTIONS);
    let options = options.map(|options| model::sorted_in(doc, &options));
    let options = options.unwrap_or_default().into_iter();
    let read = options.map(|option| SelectOption {
        id: OptionId::stored(&option.id),
        name: option.get(NAME).unwrap_or_default().to_string(),
        color: option
            .get(COLOR)
            .and_then(|color| color.parse().ok())
            .unwrap_or_default(),
    });
    read.collect()
}

pub(crate) fn name_options_at(
    doc: &AutoCommit,
    block: &BlockId,
    field: &mut Field,
    (cell, hash): (&Cell, &ChangeHash),
) {
    let entry =
        any_entry(doc, block).and_then(|entry| fields_entry(doc, &entry, field.id.as_str()));
    let Some(options) = entry.and_then(|entry| model::child(doc, &entry, OPTIONS)) else {
        return;
    };
    let chosen = values::ids(cell);
    let known = field.options.iter_mut();
    for option in known.filter(|option| chosen.contains(&option.id.as_str())) {
        let entry = model::child(doc, &options, option.id.as_str());
        let then = entry.and_then(|entry| doc.get_at(&entry, NAME, [*hash]).ok()?);
        if let Some(name) = then.as_ref().and_then(|(name, _)| name.as_str()) {
            name.clone_into(&mut option.name);
        }
    }
}

fn read_field(doc: &AutoCommit, fields: &ObjId, field: model::Entry) -> Option<Field> {
    let kind = FieldKind::of(field.get(KIND)?)?;
    let options = match kind {
        FieldKind::Select => options_in(doc, &model::child(doc, fields, &field.id)?),
        _ => Vec::new(),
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
            .and_then(|json| serde_json::from_str::<NumberFormat>(json).ok())
            .unwrap_or_default()
            .fitting(kind),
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
    let (shown, kind) = (&field.name, field.kind_label());
    Some(if details.is_empty() {
        format!("{shown} ({kind})")
    } else {
        format!("{shown} ({kind}: {})", details.join(", "))
    })
}

fn fields_entry(doc: &AutoCommit, entry: &ObjId, field: &str) -> Option<ObjId> {
    model::child(doc, &model::child(doc, entry, FIELDS)?, field)
}

fn not_sorted(row: &model::Entry) -> Vec<(String, String)> {
    row.under(NOT_SORTED)
        .filter_map(|(key, _)| key.split_once('/'))
        .map(|(field, choice)| (field.to_owned(), choice.to_owned()))
        .collect()
}

fn held_cells(stored: &str) -> Option<Vec<(FieldId, Cell)>> {
    let cells: Vec<_> = serde_json::from_str(stored).ok()?;
    names_each_once(&cells).then_some(cells)
}

fn origin(row: &model::Entry) -> Option<&str> {
    row.get(OUTSIDE)
        .or_else(|| row.under(COPY_ORIGIN).next().map(|(_, value)| value))
}

fn outside_state(row: &model::Entry) -> Option<OutsideState> {
    let stored = origin(row);
    let read = stored.and_then(|stored| serde_json::from_str::<Outside>(stored).ok());
    let held = row.get(HELD);
    match (held.is_some(), read.map(|outside| outside.state)) {
        (true, Some(state @ (OutsideState::Unchecked | OutsideState::Unfit)))
            if held.and_then(held_cells).is_some() =>
        {
            Some(state)
        }
        (true, _) => Some(OutsideState::Held),
        (false, Some(OutsideState::Passed)) => Some(OutsideState::Passed),
        (false, _) => stored.map(|_| OutsideState::LetThrough),
    }
}

type HeldRow = (Option<Outside>, Option<Vec<(FieldId, Cell)>>);

pub(crate) fn held(doc: &AutoCommit, block: &BlockId, row_id: &RowId) -> Result<HeldRow, Error> {
    let entry = row(doc, block, row_id)?;
    let stored = |key: &str| model::string(doc, &entry, key);
    let outside = stored(OUTSIDE)
        .or_else(|| {
            let copy = doc.keys(&entry).find(|key| key.starts_with(COPY_ORIGIN))?;
            stored(&copy)
        })
        .and_then(|stored| serde_json::from_str(&stored).ok());
    let cells = stored(HELD).and_then(|stored| held_cells(&stored));
    Ok((outside, cells))
}

pub(crate) fn hold(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    cells: &[(FieldId, Cell)],
) -> Result<(), Error> {
    let entry = row(doc, block, row_id)?;
    let stored = serde_json::to_string(cells).map_err(|_| Error::WrongKind)?;
    doc.put(&entry, HELD, stored)?;
    index.place_outside(row_id, OutsideState::Unchecked);
    Ok(())
}

pub(crate) fn release(doc: &mut AutoCommit, block: &BlockId, row_id: &RowId) -> Result<(), Error> {
    let entry = row(doc, block, row_id)?;
    Ok(doc.delete(&entry, HELD)?)
}

pub(crate) fn is_origin(key: &str) -> bool {
    key == OUTSIDE || key.starts_with(COPY_ORIGIN)
}

pub(crate) fn put_origin(
    doc: &mut AutoCommit,
    row: &ObjId,
    outside: &Outside,
) -> Result<(), Error> {
    let key = format!("{COPY_ORIGIN}{}", crate::id::fresh()?);
    let stored = serde_json::to_string(outside).map_err(|_| Error::WrongKind)?;
    Ok(doc.put(row, key, stored)?)
}

pub(crate) fn mark_copy(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    origin: &Outside,
) -> Result<(), Error> {
    let entry = row(doc, block, row_id)?;
    let mut outside = origin.clone();
    if outside.state.withheld() {
        outside.state = OutsideState::Passed;
    }
    put_origin(doc, &entry, &outside)?;
    if index.outside(row_id).is_none() {
        index.place_outside(row_id, outside.state);
    }
    Ok(())
}

pub(crate) fn set_outside(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    outside: &Outside,
) -> Result<(), Error> {
    let entry = row(doc, block, row_id)?;
    let stored = serde_json::to_string(outside).map_err(|_| Error::WrongKind)?;
    doc.put(&entry, OUTSIDE, stored)?;
    index.place_outside(row_id, outside.state);
    Ok(())
}

fn marks(
    doc: &AutoCommit,
    rows: &ObjId,
    row: &model::Entry,
    shapes: &HashMap<String, Shape>,
    cells: &mut HashMap<String, Cell>,
) -> HashMap<String, AiMark> {
    let mut read = HashMap::new();
    for (field, stored) in row.under(MARK) {
        let Ok(mark) = serde_json::from_str::<AiMark>(stored) else {
            continue;
        };
        if let MarkState::Filled(choice) = &mark.state
            && let Some(shape) = shapes.get(field).filter(|shape| !shape.several)
            && let Some(own) = chosen_beside(doc, rows, &row.id, field, shape, &choice.cell())
        {
            cells.insert(field.to_owned(), own);
        }
        if shapes.contains_key(field) && mark.fits(cells.get(field)) {
            read.insert(field.to_owned(), mark);
        }
    }
    read
}

fn chosen_beside(
    doc: &AutoCommit,
    rows: &ObjId,
    row: &str,
    field: &str,
    shape: &Shape,
    filled: &Cell,
) -> Option<Cell> {
    let cells = model::child(doc, &model::child(doc, rows, row)?, CELLS)?;
    if let Cell::Select(filled) = filled {
        let held = values::stored(doc, &cells, field).into_iter();
        let others = held.map(|(_, id)| id).filter(|id| id != filled.as_str());
        return Some(shape.cell(others.collect())).filter(|cell| *cell != Cell::Empty);
    }
    let values = doc.get_all(cells, field).ok()?;
    if values.len() < 2 {
        return None;
    }
    let values = values.into_iter().rev();
    let mut others = values.filter_map(|(value, _)| match value {
        Value::Scalar(value) => scalar_cell(shape.kind, &value.into_owned().into()),
        Value::Object(_) => None,
    });
    others.find(|cell| cell != filled)
}

fn scalar_cell(kind: FieldKind, value: &ScalarValueRef<'_>) -> Option<Cell> {
    Some(match (kind, value) {
        (FieldKind::Text, ScalarValueRef::Str(text)) => Cell::Text(text.to_string()),
        (FieldKind::Number, ScalarValueRef::F64(number)) => Cell::Number(*number),
        (FieldKind::Date, ScalarValueRef::Str(date)) if valid_date(date) => {
            Cell::Date(date.to_string())
        }
        (FieldKind::Checkbox, ScalarValueRef::Boolean(ticked)) => Cell::Checkbox(*ticked),
        (FieldKind::Agent, ScalarValueRef::Str(stored)) => {
            Cell::Agent(serde_json::from_str(stored).ok()?)
        }
        (FieldKind::Number | FieldKind::Date | FieldKind::Checkbox, ScalarValueRef::Str(text)) => {
            Cell::Text(text.to_string())
        }
        _ => return None,
    })
}

fn cells(
    doc: &AutoCommit,
    rows: &ObjId,
    row: &str,
    shapes: &HashMap<String, Shape>,
) -> HashMap<String, Cell> {
    let Some(cells) = model::child(doc, rows, row).and_then(|row| model::child(doc, &row, CELLS))
    else {
        return HashMap::new();
    };
    let mut found = Cells::default();
    for item in doc.map_range(&cells, ..) {
        found.take(doc, shapes, &item);
    }
    found.read(shapes)
}

fn cell(doc: &AutoCommit, kind: FieldKind, item: &MapRangeItem<'_>) -> Option<Cell> {
    match (kind, &item.value) {
        (FieldKind::File, ValueRef::Object(ObjType::List)) => {
            let files: Vec<_> = doc
                .list_range(item.id(), ..MAX_FILES)
                .filter(|item| matches!(item.value, ValueRef::Object(ObjType::Map)))
                .filter_map(|item| model::file(doc, &item.id()))
                .collect();
            (!files.is_empty()).then_some(Cell::Files(files))
        }
        (kind, ValueRef::Scalar(value)) => scalar_cell(kind, value),
        _ => None,
    }
}
