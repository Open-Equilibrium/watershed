use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ChangeHash, ObjId, ObjType, ROOT, ReadDoc, ScalarValue, Value};
use serde::{Deserialize, Serialize};

use crate::model::{self, BLOCKS, KIND, NAME, SORT, WRITTEN};
use crate::numbering::{self, GIVEN, NUMBER, PREFIX};
use crate::row_move::{self, Kept, RowAt};
use crate::shown_id::{self, MAX_NUMBER, NumberedId};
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
pub const MAX_LINKS: usize = 50;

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
    pub id: RowId,
    pub name: String,
    pub shown_id: Option<String>,
    pub page: bool,
    pub table: Option<BlockId>,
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
        match self.cell(field) {
            Some(Cell::Number(number)) => Some(*number),
            Some(_) => None,
            None => match self.computed(field)? {
                crate::Value::Number(number) => Some(*number),
                _ => None,
            },
        }
    }
}

pub(crate) struct Index {
    pub(crate) rows: Vec<Indexed>,
    pub(crate) positions: HashMap<RowId, usize>,
    pub(crate) stamp: u64,
    ids: Vec<(FieldId, String)>,
    unnumbered: bool,
    pub(crate) moved: HashMap<RowId, RowAt>,
}

fn stamp() -> u64 {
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

impl Index {
    pub(crate) fn read(doc: &AutoCommit, block: &BlockId) -> Result<Self, Error> {
        let entry = entry(doc, block)?;
        let kinds = kinds(doc, &entry)?;
        let rows_map = map(doc, &entry, ROWS)?;
        let number_key = numbering::number_key(doc, &entry);
        let rows = model::sorted_in(doc, &rows_map)
            .into_iter()
            .map(|row| Indexed::read(doc, &rows_map, &row, &kinds, &number_key))
            .collect();
        let mut index = Self {
            rows,
            positions: HashMap::new(),
            stamp: stamp(),
            ids: Vec::new(),
            unnumbered: false,
            moved: row_move::all_moved(doc, block).into_iter().collect(),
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
        let kinds = kinds(doc, &entry)?;
        let rows_map = map(doc, &entry, ROWS)?;
        let number_key = numbering::number_key(doc, &entry);
        let mut renumbered = false;
        let mut placed: HashMap<&RowId, Indexed> = HashMap::new();
        let mut from = self.rows.len();
        for row in rows {
            match row_move::moved(doc, block, row) {
                Some(moved) => self.moved.insert(row.clone(), moved.to),
                None => self.moved.remove(row),
            };
            let known = self.positions.get(row).map(|&at| &self.rows[at]);
            let shared = known.is_some_and(Indexed::shares_id);
            let read = model::child(doc, &rows_map, row.as_str())
                .and_then(|stored| model::entry_of(doc, row.as_str(), &stored))
                .map(|stored| {
                    let mut read = Indexed::read(doc, &rows_map, &stored, &kinds, &number_key);
                    read.show_ids(&self.ids, shared);
                    read
                });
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
        self.rows
            .extract_if(from.., |row| !self.positions.contains_key(&row.id))
            .for_each(drop);
        for row in placed.values() {
            from = from.min(self.spot(&row.sort, &row.id));
        }
        if !placed.is_empty() {
            self.rows.extend(placed.into_values());
            self.rows[from..]
                .sort_by(|one, other| (&one.sort, &one.id).cmp(&(&other.sort, &other.id)));
        }
        self.reposition(from);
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
        crate::sort_key::at(&self.rows, place, |row| &row.id, |row| Some(&row.sort))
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
        let index = self.spot(&placed.sort, &placed.id);
        self.rows.insert(index, placed);
        self.reposition(index);
    }

    fn spot(&self, sort: &str, id: &RowId) -> usize {
        self.rows
            .partition_point(|row| (row.sort.as_str(), &row.id) < (sort, id))
    }

    fn move_to(&mut self, row: &RowId, place: Place<&RowId>) -> Result<String, Error> {
        let &at = self.positions.get(row).ok_or(Error::NotFound)?;
        let moved = self.rows.remove(at);
        let sort = match self.key_at(place) {
            Ok(sort) => sort,
            Err(error) => {
                self.rows.insert(at, moved);
                return Err(error);
            }
        };
        let index = self.spot(&sort, &moved.id);
        self.rows.insert(
            index,
            Indexed {
                sort: sort.clone(),
                ..moved
            },
        );
        self.reposition(at.min(index));
        Ok(sort)
    }

    fn remove(&mut self, row: &RowId) {
        if let Some(index) = self.positions.remove(row) {
            let gone = self.rows.remove(index);
            self.reposition(index);
            if gone.shares_id() {
                self.fill_ids();
            }
        }
    }

    fn set(&mut self, row: &RowId, field: &FieldId, cell: &Cell) {
        self.stamp = stamp();
        if let Some(&index) = self.positions.get(row) {
            self.rows[index].set(field, cell.clone());
        }
    }
}

fn kinds(doc: &AutoCommit, entry: &ObjId) -> Result<HashMap<String, FieldKind>, Error> {
    let fields = map(doc, entry, FIELDS)?;
    Ok(model::sorted_in(doc, &fields)
        .into_iter()
        .filter_map(|field| Some((field.id.clone(), kind(field.get(KIND))?)))
        .collect())
}

impl Indexed {
    fn read(
        doc: &AutoCommit,
        rows: &ObjId,
        row: &model::Entry,
        kinds: &HashMap<String, FieldKind>,
        number_key: &str,
    ) -> Self {
        Self {
            sort: row.sort().unwrap_or_default().to_string(),
            cells: cells(doc, rows, &row.id, kinds),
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
    let siblings = model::sorted_in(doc, fields);
    if siblings.len() >= MAX_FIELDS {
        return Err(Error::TooMany);
    }
    if kind == FieldKind::Agent
        && siblings
            .iter()
            .any(|field| self::kind(field.get(KIND)) == Some(FieldKind::Agent))
    {
        return Err(Error::TooMany);
    }
    let sort = model::sort_at(&siblings, place.map(|after| after.as_str()))?;
    let entry = model::insert_in(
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

fn convertible(kind: FieldKind) -> bool {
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
    to: FieldKind,
) -> Result<(), Error> {
    let (field_entry, from) = field(doc, block, field_id)?;
    if !convertible(from) || !convertible(to) {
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
        fresh_options(cells, &names, &by_name)?
    } else {
        Vec::new()
    };
    doc.put(&field_entry, KIND, kind_name(to))?;
    for name in fresh {
        let option = add_option(doc, block, field_id, &name, (by_name.len() % 10) as u8)?;
        by_name.insert(name, option.to_string());
    }
    index.stamp = stamp();
    for row in &mut index.rows {
        let Some(cell) = row.cells.get(key) else {
            continue;
        };
        let converted = converted(cell, &display(cell, &names), to, &by_name);
        let entry = model::child(doc, &rows, row.id.as_str()).ok_or(Error::NotFound)?;
        put_cell(doc, &map(doc, &entry, CELLS)?, key, &converted)?;
        row.set(field_id, converted);
    }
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
) -> Result<Vec<String>, Error> {
    let mut seen = HashSet::new();
    let mut fresh = Vec::new();
    for cell in cells {
        let name = display(cell, names);
        if !name.is_empty() && !by_name.contains_key(&name) && seen.insert(name.clone()) {
            fresh.push(name);
            if names.len() + fresh.len() > MAX_OPTIONS {
                return Err(Error::TooMany);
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
    to: FieldKind,
) -> Result<Conversion, Error> {
    if !convertible(known.kind) || !convertible(to) {
        return Err(Error::WrongKind);
    }
    let (names, by_name) = option_names(doc, &field(doc, block, &known.id)?.0);
    let cells = || rows.iter().filter_map(|row| row.cell(&known.id));
    if to == FieldKind::Select {
        fresh_options(cells(), &names, &by_name)?;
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

fn display(cell: &Cell, names: &HashMap<String, String>) -> String {
    match cell {
        Cell::Empty => String::new(),
        Cell::Text(text) | Cell::Date(text) => text.clone(),
        Cell::Number(number) => number.to_string(),
        Cell::Select(option) => names.get(option.as_str()).cloned().unwrap_or_default(),
        Cell::Checkbox(true) => "true".into(),
        Cell::Checkbox(false) => String::new(),
        Cell::Files(_) | Cell::Links(_) | Cell::Agent(_) | Cell::Id(_) => String::new(),
    }
}

fn converted(cell: &Cell, text: &str, to: FieldKind, options: &HashMap<String, String>) -> Cell {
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
    let options = select_options(doc, block, field_id)?;
    let siblings = model::sorted_in(doc, &options);
    if siblings.len() >= MAX_OPTIONS {
        return Err(Error::TooMany);
    }
    let sort = model::sort_at(&siblings, Place::Last)?;
    let option = OptionId::new()?;
    model::insert_in(
        doc,
        &options,
        option.as_str(),
        &[(NAME, name), (COLOR, &color.to_string()), (SORT, &sort)],
    )?;
    Ok(option)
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
    let selected = Cell::Select(option.clone());
    let holders: Vec<RowId> = index
        .entries()
        .filter(|(_, cells)| cells.get(field_id.as_str()) == Some(&selected))
        .map(|(row, _)| row.clone())
        .collect();
    for row in holders {
        set_cell(doc, index, block, &row, field_id, &Cell::Empty)?;
    }
    model::mark_deleted(doc, &option_entry)
}

pub(crate) fn add_row(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    place: Place<&RowId>,
) -> Result<RowId, Error> {
    if index.awaits_numbers() {
        numbering::number_rows(doc, index, block, None)?;
    }
    let table = entry(doc, block)?;
    let rows = map(doc, &table, ROWS)?;
    let sort = index.key_at(place)?;
    let row = RowId::new()?;
    let entry = model::insert_in(doc, &rows, row.as_str(), &[(SORT, &sort)])?;
    doc.put_object(&entry, CELLS, ObjType::Map)?;
    let number = match index.ids.is_empty() {
        true => None,
        false => numbering::number_row(doc, &table, &entry)?,
    };
    index.insert(sort, row.clone(), number);
    Ok(row)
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
    let kinds = HashMap::from([(field.id.to_string(), field.kind)]);
    cells(doc, &rows, row.as_str(), &kinds).remove(field.id.as_str())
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
) -> Result<FieldKind, Error> {
    let (field_entry, kind) = field(doc, block, field_id)?;
    match (kind, value) {
        (FieldKind::Id, _) => return Err(Error::WrongKind),
        (FieldKind::File, Cell::Files(files)) if files.len() > MAX_FILES => {
            return Err(Error::TooMany);
        }
        (FieldKind::Link, Cell::Links(rows)) if rows.len() > MAX_LINKS => {
            return Err(Error::TooMany);
        }
        (FieldKind::Link, Cell::Links(_)) if model::string(doc, &field_entry, LINK).is_none() => {
            return Err(Error::WrongKind);
        }
        (_, Cell::Empty)
        | (FieldKind::File, Cell::Files(_))
        | (FieldKind::Link, Cell::Links(_))
        | (FieldKind::Text, Cell::Text(_))
        | (FieldKind::Checkbox, Cell::Checkbox(_)) => {}
        (FieldKind::Number, Cell::Number(number)) if number.is_finite() => {}
        (FieldKind::Date, Cell::Date(date)) if valid_date(date) => {}
        (FieldKind::Select, Cell::Select(option)) => {
            let options = map(doc, &field_entry, OPTIONS)?;
            model::live_in(doc, &options, option.as_str()).ok_or(Error::NotFound)?;
        }
        _ => return Err(Error::WrongKind),
    }
    Ok(kind)
}

pub(crate) fn set_cell(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    field_id: &FieldId,
    value: &Cell,
) -> Result<(), Error> {
    check_cell(doc, block, field_id, value)?;
    write_cell(doc, index, block, row_id, field_id, value)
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
        value => set_cell(doc, index, block, row, field, value),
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
    write_cell(doc, index, block, row_id, field_id, &cell)
}

fn write_cell(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    field_id: &FieldId,
    value: &Cell,
) -> Result<(), Error> {
    let cells = map(doc, &row(doc, block, row_id)?, CELLS)?;
    let stored = match value {
        Cell::Number(number) => Cell::Number(*number + 0.0),
        Cell::Files(files) if files.is_empty() => Cell::Empty,
        Cell::Links(rows) if rows.is_empty() => Cell::Empty,
        value => value.clone(),
    };
    put_cell(doc, &cells, field_id.as_str(), &stored)?;
    index.set(row_id, field_id, &stored);
    Ok(())
}

pub(crate) fn set_first_cell(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    field_id: &FieldId,
    kind: FieldKind,
    value: &Cell,
) -> Result<(), Error> {
    let (_, from) = field(doc, block, field_id)?;
    if from != FieldKind::Text
        || kind == FieldKind::Text
        || index
            .rows
            .iter()
            .any(|row| row.cells.contains_key(field_id.as_str()))
    {
        return Err(Error::WrongKind);
    }
    set_kind(doc, index, block, field_id, kind)?;
    set_cell(doc, index, block, row_id, field_id, value)
}

fn put_cell(doc: &mut AutoCommit, cells: &ObjId, field: &str, value: &Cell) -> Result<(), Error> {
    let scalar = match value {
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
        Cell::Links(rows) => {
            let list = doc.put_object(cells, field, ObjType::List)?;
            for (at, row) in rows.iter().enumerate() {
                doc.insert(&list, at, row.as_str())?;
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
) -> Result<(), Error> {
    let source = entry(from, from_block)?;
    let copied = model::insert(to, BLOCKS, to_block.as_str(), &[(KIND, DATABASE)])?;
    if let Some(given) = numbering::given(from, &source) {
        to.put(&copied, GIVEN, given)?;
    }
    let fields = to.put_object(&copied, FIELDS, ObjType::Map)?;
    let rows = to.put_object(&copied, ROWS, ObjType::Map)?;
    let mut kinds = HashMap::new();
    for field in model::sorted_in(from, &map(from, &source, FIELDS)?) {
        let Some(kind) = kind(field.get(KIND)) else {
            continue;
        };
        let text = |key| field.get(key).unwrap_or_default();
        let formula = text(FORMULA).replace(
            &format!("{{{}.", from_block.as_str()),
            &format!("{{{}.", to_block.as_str()),
        );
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
        if let Some(link) = field.get(LINK) {
            to.put(&entry, LINK, link)?;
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
        kinds.insert(field.id.clone(), kind);
    }
    let source_rows = map(from, &source, ROWS)?;
    let number_key = numbering::number_key(from, &source);
    for row in model::sorted_in(from, &source_rows) {
        let sort = row.get(SORT).unwrap_or_default();
        let entry = model::insert_in(to, &rows, &row.id, &[(SORT, sort)])?;
        if let Some(number) = row.get(&number_key).and_then(|number| number.parse().ok()) {
            to.put(&entry, NUMBER, ScalarValue::Uint(number))?;
        }
        let cells_map = to.put_object(&entry, CELLS, ObjType::Map)?;
        for (field, cell) in cells(from, &source_rows, &row.id, &kinds) {
            if matches!(cell, Cell::Agent(_)) {
                continue;
            }
            put_cell(to, &cells_map, &field, &cell)?;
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
    let fields = map(doc, &entry, FIELDS)?;
    let fields = model::sorted_in(doc, &fields)
        .into_iter()
        .filter_map(|field| {
            let kind = kind(field.get(KIND))?;
            let options = if kind == FieldKind::Select {
                model::child(doc, &fields_entry(doc, &entry, &field.id)?, OPTIONS)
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
            })
        })
        .collect();
    Ok(Some(Database {
        name: String::new(),
        fields,
    }))
}

pub(crate) fn shown_field(doc: &AutoCommit, block: &BlockId, field: &str) -> Option<String> {
    let fields = read(doc, block).ok()??.fields;
    let field = fields.iter().find(|shown| shown.id.as_str() == field)?;
    let options: Vec<&str> = field
        .options
        .iter()
        .map(|option| option.name.as_str())
        .collect();
    let (name, kind) = (&field.name, kind_label(field.kind));
    Some(if options.is_empty() {
        format!("{name} ({kind})")
    } else {
        format!("{name} ({kind}: {})", options.join(", "))
    })
}

#[derive(PartialEq)]
pub(crate) struct ShownCell {
    field: FieldId,
    cell: Cell,
    pub(crate) text: String,
}

impl ShownCell {
    pub(crate) fn since(&self, before: &[Self]) -> String {
        let alike =
            |was: &&Self| was.field == self.field && was.text == self.text && was.cell != self.cell;
        match before.iter().find(alike) {
            Some(was) => {
                let note = self.cell.told_apart_from(&was.cell);
                format!("{} ({note})", self.text).trim_start().to_owned()
            }
            None => self.text.clone(),
        }
    }
}

pub(crate) fn shown_row(
    doc: &AutoCommit,
    block: &BlockId,
    row: &str,
    title: &mut dyn FnMut(&BlockId, &RowId) -> String,
) -> Option<Vec<ShownCell>> {
    let fields = read(doc, block).ok()??.fields;
    let rows = map(doc, &entry(doc, block).ok()?, ROWS).ok()?;
    let kinds = fields
        .iter()
        .map(|field| (field.id.to_string(), field.kind))
        .collect();
    let mut cells = cells(doc, &rows, row, &kinds);
    let shown = fields.into_iter().filter_map(|field| {
        let cell = cells.remove(field.id.as_str())?;
        let text = match &cell {
            Cell::Empty | Cell::Checkbox(false) => return None,
            Cell::Checkbox(true) => field.name,
            Cell::Links(rows) => {
                let table = field.link.as_ref()?;
                let titles: Vec<String> = rows.iter().map(|row| title(table, row)).collect();
                titles.join(", ")
            }
            cell => cell.text(&field),
        };
        Some(ShownCell {
            field: field.id,
            cell,
            text,
        })
    });
    Some(shown.collect())
}

fn fields_entry(doc: &AutoCommit, entry: &ObjId, field: &str) -> Option<ObjId> {
    model::child(doc, &model::child(doc, entry, FIELDS)?, field)
}

fn cells(
    doc: &AutoCommit,
    rows: &ObjId,
    row: &str,
    kinds: &HashMap<String, FieldKind>,
) -> HashMap<String, Cell> {
    let Some(cells) = model::child(doc, rows, row).and_then(|row| model::child(doc, &row, CELLS))
    else {
        return HashMap::new();
    };
    let mut read = HashMap::new();
    for (field, kind) in kinds {
        let value = match doc.get(&cells, field.as_str()) {
            Ok(Some((Value::Scalar(value), _))) => value,
            Ok(Some((Value::Object(ObjType::List), list))) if *kind == FieldKind::Link => {
                let rows: Vec<RowId> = (0..doc.length(&list).min(MAX_LINKS))
                    .filter_map(|at| match doc.get(&list, at) {
                        Ok(Some((Value::Scalar(row), _))) => match row.as_ref() {
                            ScalarValue::Str(row) => Some(RowId::stored(row)),
                            _ => None,
                        },
                        _ => None,
                    })
                    .collect();
                if !rows.is_empty() {
                    read.insert(field.clone(), Cell::Links(rows));
                }
                continue;
            }
            Ok(Some((Value::Object(ObjType::List), list))) if *kind == FieldKind::File => {
                let files: Vec<_> = (0..doc.length(&list).min(MAX_FILES))
                    .filter_map(|at| match doc.get(&list, at) {
                        Ok(Some((Value::Object(ObjType::Map), entry))) => model::file(doc, &entry),
                        _ => None,
                    })
                    .collect();
                if !files.is_empty() {
                    read.insert(field.clone(), Cell::Files(files));
                }
                continue;
            }
            _ => continue,
        };
        let cell = match (kind, value.as_ref()) {
            (FieldKind::Text, ScalarValue::Str(text)) => Cell::Text(text.to_string()),
            (FieldKind::Number, ScalarValue::F64(number)) => Cell::Number(*number),
            (FieldKind::Date, ScalarValue::Str(date)) if valid_date(date) => {
                Cell::Date(date.to_string())
            }
            (FieldKind::Checkbox, ScalarValue::Boolean(ticked)) => Cell::Checkbox(*ticked),
            (FieldKind::Select, ScalarValue::Str(option)) => Cell::Select(OptionId::stored(option)),
            (FieldKind::Agent, ScalarValue::Str(stored)) => match serde_json::from_str(stored) {
                Ok(worker) => Cell::Agent(worker),
                Err(_) => continue,
            },
            (FieldKind::Number | FieldKind::Date | FieldKind::Checkbox, ScalarValue::Str(text)) => {
                Cell::Text(text.to_string())
            }
            _ => continue,
        };
        read.insert(field.clone(), cell);
    }
    read
}
