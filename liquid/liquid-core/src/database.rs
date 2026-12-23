use std::collections::{HashMap, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ReadDoc, ScalarValue, Value};
use serde::{Deserialize, Serialize};

use crate::ai_mark::{AiMark, MARK, MarkState, NOT_SORTED, mark_key, not_sorted_key};
use crate::model::{self, BLOCKS, KIND, NAME, SORT, WRITTEN};
use crate::outside_row::{Outside, OutsideState};
use crate::{BlockId, Cell, Error, FieldId, FieldKind, OptionId, Place, RowId};

const DATABASE: &str = "database";
const FIELDS: &str = "fields";
pub(crate) const ROWS: &str = "rows";
pub(crate) const CELLS: &str = "cells";
const OUTSIDE: &str = "outside";
const HELD: &str = "held";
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub id: FieldId,
    pub name: String,
    pub kind: FieldKind,
    pub options: Vec<SelectOption>,
    pub formula: String,
    pub format: NumberFormat,
    pub link: Option<BlockId>,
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
    pub links: Vec<(FieldId, Vec<(RowId, String)>)>,
    pub marks: Vec<(FieldId, AiMark)>,
    pub outside: Option<OutsideState>,
    pub page: bool,
    pub linked: Vec<RowId>,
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
    positions: HashMap<RowId, usize>,
}

pub(crate) struct Indexed {
    pub(crate) sort: String,
    pub(crate) id: RowId,
    pub(crate) cells: HashMap<String, Cell>,
    pub(crate) marks: HashMap<String, AiMark>,
    pub(crate) outside: Option<OutsideState>,
    pub(crate) not_sorted: HashSet<String>,
    pub(crate) written: bool,
}

impl Index {
    pub(crate) fn read(doc: &AutoCommit, block: &BlockId) -> Result<Self, Error> {
        let entry = entry(doc, block)?;
        let kinds = kinds(doc, &entry)?;
        let rows_map = map(doc, &entry, ROWS)?;
        let rows = model::sorted_in(doc, &rows_map)
            .into_iter()
            .map(|row| Indexed::read(doc, &rows_map, &row, &kinds))
            .collect();
        let mut index = Self {
            rows,
            positions: HashMap::new(),
        };
        index.reposition(0);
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
        let mut placed: HashMap<&RowId, Indexed> = HashMap::new();
        let mut from = self.rows.len();
        for row in rows {
            let read = model::child(doc, &rows_map, row.as_str())
                .and_then(|stored| model::entry_of(doc, row.as_str(), &stored))
                .map(|stored| Indexed::read(doc, &rows_map, &stored, &kinds));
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
        Ok(())
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (&RowId, &HashMap<String, Cell>)> {
        self.rows.iter().map(|row| (&row.id, &row.cells))
    }

    pub(crate) fn cells(&self, row: &RowId) -> Option<&HashMap<String, Cell>> {
        Some(&self.rows[*self.positions.get(row)?].cells)
    }

    pub(crate) fn marks(&self, row: &RowId) -> Option<&HashMap<String, AiMark>> {
        Some(&self.rows[*self.positions.get(row)?].marks)
    }

    pub(crate) fn chosen_by_person(&self, row: &RowId, field: &FieldId) -> bool {
        let at = self.positions.get(row);
        at.is_some_and(|at| self.rows[*at].chosen_by_person(field).is_some())
    }

    pub(crate) fn outside(&self, row: &RowId) -> Option<OutsideState> {
        self.rows[*self.positions.get(row)?].outside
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
        for (at, row) in self.rows.iter().enumerate().skip(from) {
            self.positions.insert(row.id.clone(), at);
        }
    }

    fn key_at(&self, place: Place<&RowId>) -> Result<String, Error> {
        crate::sort_key::at(&self.rows, place, |row| &row.id, |row| Some(&row.sort))
    }

    fn insert(&mut self, sort: String, id: RowId) {
        self.place(Indexed {
            sort,
            id,
            cells: HashMap::new(),
            marks: HashMap::new(),
            outside: None,
            not_sorted: HashSet::new(),
            written: false,
        });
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
            self.rows.remove(index);
            self.reposition(index);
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
    ) -> Self {
        let mut cells = cells(doc, rows, &row.id, kinds);
        Self {
            sort: row.sort().unwrap_or_default().to_string(),
            marks: marks(doc, rows, row, kinds, &mut cells),
            cells,
            id: RowId::stored(&row.id),
            outside: outside_state(row),
            not_sorted: not_sorted(row),
            written: row.get(WRITTEN) == Some("true"),
        }
    }

    pub(crate) fn chosen_by_person(&self, field: &FieldId) -> Option<&Cell> {
        let field = field.as_str();
        let own = !self.marks.contains_key(field) && !self.not_sorted.contains(field);
        self.cells.get(field).filter(|_| own)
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
        _ => return None,
    })
}

fn entry(doc: &AutoCommit, block: &BlockId) -> Result<ObjId, Error> {
    let entry = model::live(doc, BLOCKS, block.as_str()).ok_or(Error::NotFound)?;
    if model::string(doc, &entry, KIND).as_deref() != Some(DATABASE) {
        return Err(Error::NotFound);
    }
    Ok(entry)
}

pub(crate) fn map(doc: &AutoCommit, entry: &ObjId, key: &str) -> Result<ObjId, Error> {
    model::child(doc, entry, key).ok_or_else(|| Error::Document(format!("no {key} map")))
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
    let mut names = HashMap::new();
    let mut by_name = HashMap::new();
    if let Some(options) = model::child(doc, &field_entry, OPTIONS) {
        for option in model::sorted_in(doc, &options) {
            let name = option.get(NAME).unwrap_or_default().to_owned();
            by_name.insert(name.clone(), option.id.clone());
            names.insert(option.id, name);
        }
    }
    let key = field_id.as_str();
    let mut fresh = Vec::new();
    if to == FieldKind::Select {
        let mut seen = HashSet::new();
        for cell in index.rows.iter().filter_map(|row| row.cells.get(key)) {
            let name = display(cell, &names);
            if !name.is_empty() && !by_name.contains_key(&name) && seen.insert(name.clone()) {
                fresh.push(name);
                if names.len() + fresh.len() > MAX_OPTIONS {
                    return Err(Error::TooMany);
                }
            }
        }
    }
    doc.put(&field_entry, KIND, kind_name(to))?;
    for name in fresh {
        let option = add_option(doc, block, field_id, &name, (by_name.len() % 10) as u8)?;
        by_name.insert(name, option.to_string());
    }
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

fn display(cell: &Cell, names: &HashMap<String, String>) -> String {
    match cell {
        Cell::Empty => String::new(),
        Cell::Text(text) | Cell::Date(text) => text.clone(),
        Cell::Number(number) => number.to_string(),
        Cell::Select(option) => names.get(option.as_str()).cloned().unwrap_or_default(),
        Cell::Checkbox(true) => "true".into(),
        Cell::Checkbox(false) => String::new(),
        Cell::Files(_) | Cell::Links(_) | Cell::Agent(_) => String::new(),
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
        set_cell(doc, index, block, &row, field_id, &Cell::Empty, false)?;
    }
    model::mark_deleted(doc, &option_entry)
}

pub(crate) fn add_row(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    place: Place<&RowId>,
) -> Result<RowId, Error> {
    let rows = map(doc, &entry(doc, block)?, ROWS)?;
    let sort = index.key_at(place)?;
    let row = RowId::new()?;
    let entry = model::insert_in(doc, &rows, row.as_str(), &[(SORT, &sort)])?;
    doc.put_object(&entry, CELLS, ObjType::Map)?;
    index.insert(sort, row.clone());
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
    by_person: bool,
) -> Result<(), Error> {
    check_cell(doc, block, field_id, value)?;
    write_cell(doc, index, block, row_id, field_id, value, by_person)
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
    write_cell(doc, index, block, row_id, field_id, &cell, false)
}

fn write_cell(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    field_id: &FieldId,
    value: &Cell,
    by_person: bool,
) -> Result<(), Error> {
    let entry = row(doc, block, row_id)?;
    let cells = map(doc, &entry, CELLS)?;
    let stored = match value {
        Cell::Number(number) => Cell::Number(*number + 0.0),
        Cell::Files(files) if files.is_empty() => Cell::Empty,
        Cell::Links(rows) if rows.is_empty() => Cell::Empty,
        value => value.clone(),
    };
    put_cell(doc, &cells, field_id.as_str(), &stored)?;
    let Some(&at) = index.positions.get(row_id) else {
        return Ok(());
    };
    let known = &mut index.rows[at];
    let field = field_id.as_str();
    let same = match &stored {
        Cell::Empty => !known.cells.contains_key(field),
        stored => known.cells.get(field) == Some(stored),
    };
    if same && !by_person {
        return Ok(());
    }
    drop_key(doc, &entry, &mark_key(field_id))?;
    if !by_person && matches!(stored, Cell::Select(_) | Cell::Checkbox(_)) {
        doc.put(&entry, not_sorted_key(field_id), "1")?;
        known.not_sorted.insert(field.to_owned());
    } else if known.not_sorted.remove(field) {
        drop_key(doc, &entry, &not_sorted_key(field_id))?;
    }
    known.set(field_id, stored);
    Ok(())
}

fn drop_key(doc: &mut AutoCommit, entry: &ObjId, key: &str) -> Result<(), Error> {
    if doc.get(entry, key)?.is_some() {
        doc.delete(entry, key)?;
    }
    Ok(())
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
    if let Some(&at) = index.positions.get(row_id) {
        index.rows[at]
            .marks
            .insert(field_id.to_string(), mark.clone());
    }
    Ok(())
}

pub(crate) fn drop_revived_waits(
    restored: &mut AutoCommit,
    current: &AutoCommit,
    block: &BlockId,
    only: Option<&[RowId]>,
) -> Result<(), Error> {
    let Ok(table) = entry(restored, block) else {
        return Ok(());
    };
    let rows = map(restored, &table, ROWS)?;
    let entry = |row: &RowId| {
        let stored = model::live_in(restored, &rows, row.as_str())?;
        model::entry_of(restored, row.as_str(), &stored)
    };
    let changed = match only {
        Some(only) => only.iter().filter_map(entry).collect(),
        None => model::sorted_in(restored, &rows),
    };
    for listed in changed {
        let id = RowId::stored(&listed.id);
        let now = row(current, block, &id).ok();
        let row = row(restored, block, &id)?;
        for (field, stored) in listed.under(MARK) {
            let key = format!("{MARK}{field}");
            let stays = now
                .as_ref()
                .and_then(|now| model::string(current, now, &key));
            let mark = serde_json::from_str::<AiMark>(stored);
            if mark.is_ok_and(|mark| matches!(mark.state, MarkState::Waits { .. }))
                && stays.as_deref() != Some(stored)
            {
                restored.delete(&row, key)?;
            }
        }
    }
    Ok(())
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

pub(crate) fn set_first_cell(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    row_id: &RowId,
    field_id: &FieldId,
    (kind, by_person): (FieldKind, bool),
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
    set_cell(doc, index, block, row_id, field_id, value, by_person)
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
    for row in model::sorted_in(from, &source_rows) {
        if row.get(HELD).is_some() {
            continue;
        }
        let sort = row.get(SORT).unwrap_or_default();
        let entry = model::insert_in(to, &rows, &row.id, &[(SORT, sort)])?;
        let cells_map = to.put_object(&entry, CELLS, ObjType::Map)?;
        let mut held = cells(from, &source_rows, &row.id, &kinds);
        let marks = marks(from, &source_rows, &row, &kinds, &mut held);
        for (field, cell) in held {
            if matches!(cell, Cell::Agent(_)) {
                continue;
            }
            put_cell(to, &cells_map, &field, &cell)?;
        }
        for (field, mark) in marks.iter().filter(|(_, mark)| !mark.open()) {
            put_mark(to, &entry, &FieldId::stored(field), mark)?;
        }
        for (field, stored) in row.under(NOT_SORTED) {
            to.put(&entry, not_sorted_key(&FieldId::stored(field)), stored)?;
        }
        if let Some(outside) = row.get(OUTSIDE) {
            to.put(&entry, OUTSIDE, outside)?;
        }
    }
    Ok(())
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

pub(crate) fn shown_row(doc: &AutoCommit, block: &BlockId, row: &str) -> Option<Vec<ShownCell>> {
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

fn not_sorted(row: &model::Entry) -> HashSet<String> {
    let fields = row.under(NOT_SORTED);
    fields.map(|(field, _)| field.to_owned()).collect()
}

fn held_cells(stored: &str) -> Option<Vec<(FieldId, Cell)>> {
    serde_json::from_str(stored).ok()
}

fn outside_state(row: &model::Entry) -> Option<OutsideState> {
    let stored = row.get(OUTSIDE);
    let read = stored.and_then(|stored| serde_json::from_str::<Outside>(stored).ok());
    let held = row.get(HELD);
    match (held.is_some(), read.map(|outside| outside.state)) {
        (true, Some(OutsideState::Unchecked)) if held.and_then(held_cells).is_some() => {
            Some(OutsideState::Unchecked)
        }
        (true, _) => Some(OutsideState::Held),
        (false, Some(OutsideState::Passed)) => Some(OutsideState::Passed),
        (false, _) => stored.map(|_| OutsideState::LetThrough),
    }
}

type Held = (Option<Outside>, Option<Vec<(FieldId, Cell)>>);

pub(crate) fn held(doc: &AutoCommit, block: &BlockId, row_id: &RowId) -> Result<Held, Error> {
    let entry = row(doc, block, row_id)?;
    let stored = |key| model::string(doc, &entry, key);
    let outside = stored(OUTSIDE).and_then(|stored| serde_json::from_str(&stored).ok());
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
    kinds: &HashMap<String, FieldKind>,
    cells: &mut HashMap<String, Cell>,
) -> HashMap<String, AiMark> {
    let mut read = HashMap::new();
    for (field, stored) in row.under(MARK) {
        let Ok(mark) = serde_json::from_str::<AiMark>(stored) else {
            continue;
        };
        if let MarkState::Filled(choice) = &mark.state
            && let Some(kind) = kinds.get(field)
            && let Some(own) = chosen_beside(doc, rows, &row.id, field, *kind, &choice.cell())
        {
            cells.insert(field.to_owned(), own);
        }
        if kinds.contains_key(field) && mark.fits(cells.get(field)) {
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
    kind: FieldKind,
    filled: &Cell,
) -> Option<Cell> {
    let entry = model::child(doc, rows, row)?;
    let values = doc.get_all(model::child(doc, &entry, CELLS)?, field).ok()?;
    if values.len() < 2 {
        return None;
    }
    values.into_iter().rev().find_map(|(value, _)| {
        let Value::Scalar(value) = value else {
            return None;
        };
        scalar_cell(kind, value.as_ref()).filter(|cell| cell != filled)
    })
}

fn scalar_cell(kind: FieldKind, value: &ScalarValue) -> Option<Cell> {
    Some(match (kind, value) {
        (FieldKind::Text, ScalarValue::Str(text)) => Cell::Text(text.to_string()),
        (FieldKind::Number, ScalarValue::F64(number)) => Cell::Number(*number),
        (FieldKind::Date, ScalarValue::Str(date)) if valid_date(date) => {
            Cell::Date(date.to_string())
        }
        (FieldKind::Checkbox, ScalarValue::Boolean(ticked)) => Cell::Checkbox(*ticked),
        (FieldKind::Select, ScalarValue::Str(option)) => Cell::Select(OptionId::stored(option)),
        (FieldKind::Agent, ScalarValue::Str(stored)) => {
            Cell::Agent(serde_json::from_str(stored).ok()?)
        }
        (FieldKind::Number | FieldKind::Date | FieldKind::Checkbox, ScalarValue::Str(text)) => {
            Cell::Text(text.to_string())
        }
        _ => return None,
    })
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
        if let Some(cell) = scalar_cell(*kind, value.as_ref()) {
            read.insert(field.clone(), cell);
        }
    }
    read
}
