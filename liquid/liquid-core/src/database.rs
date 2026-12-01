use std::cmp::Ordering;
use std::collections::HashMap;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ReadDoc, ScalarValue, Value};
use serde::{Deserialize, Serialize};

use crate::model::{self, BLOCKS, KIND, NAME, SORT};
use crate::{BlockId, Cell, Error, FieldId, FieldKind, OptionId, Place, RowId};

const DATABASE: &str = "database";
const FIELDS: &str = "fields";
const ROWS: &str = "rows";
const CELLS: &str = "cells";
const OPTIONS: &str = "options";
const COLOR: &str = "color";
const FORMULA: &str = "formula";
const FORMAT: &str = "format";
const LINK: &str = "link";
pub const MAX_LINKS: usize = 50;

pub const MAX_FIELDS: usize = 500;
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
}

impl Row {
    pub fn cell(&self, field: &FieldId) -> Option<&Cell> {
        self.cells
            .iter()
            .find(|(id, _)| id == field)
            .map(|(_, cell)| cell)
    }
}

pub const MAX_FILTER_TEXT: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowQuery {
    pub sorts: Vec<Sort>,
    pub filters: Vec<Filter>,
    pub unit: GroupUnit,
    pub within: Option<Filter>,
    pub start: usize,
    pub limit: usize,
    pub search: Option<String>,
    pub totals: Vec<crate::FieldTotal>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupUnit {
    Day,
    Week,
    #[default]
    Month,
}

impl GroupUnit {
    fn start(self, date: &str) -> String {
        let (year, month, day) = civil(date);
        match self {
            Self::Day => date.to_string(),
            Self::Month => format!("{year:04}-{month:02}-01"),
            Self::Week => {
                let days = days_from_civil(year, month, day);
                let monday = days - (days + 3).rem_euclid(7);
                let (year, month, day) = civil_from_days(monday);
                format!("{year:04}-{month:02}-{day:02}")
            }
        }
    }
}

fn civil(date: &str) -> (i64, i64, i64) {
    let mut parts = date.split('-').map(|part| part.parse::<i64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days - era * 146_097;
    let of_year_span = (of_era - of_era / 1460 + of_era / 36524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * of_year_span + of_year_span / 4 - of_year_span / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = of_year_span + era * 400;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sort {
    pub field: FieldId,
    pub descending: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    pub field: FieldId,
    pub matches: Match,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Match {
    Empty,
    NotEmpty,
    Is(Cell),
    Contains(String),
    Between(String, String),
    IsNot(Cell),
    Above(Cell),
    Below(Cell),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub value: Cell,
    pub count: usize,
    pub rows: Vec<Row>,
    pub totals: Vec<(FieldId, crate::Value)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    pub count: usize,
    pub rows: Vec<Row>,
    pub totals: Vec<(FieldId, crate::Value)>,
    pub uses: Vec<crate::Used>,
}

pub(crate) struct Index {
    rows: Vec<Indexed>,
}

struct Indexed {
    sort: String,
    id: RowId,
    cells: HashMap<String, Cell>,
}

impl Index {
    pub(crate) fn read(doc: &AutoCommit, block: &BlockId) -> Result<Self, Error> {
        let entry = entry(doc, block)?;
        let fields = map(doc, &entry, FIELDS)?;
        let kinds: HashMap<String, FieldKind> = model::sorted_in(doc, &fields)
            .into_iter()
            .filter_map(|field| Some((field.id.clone(), kind(field.get(KIND))?)))
            .collect();
        let rows_map = map(doc, &entry, ROWS)?;
        let rows = model::sorted_in(doc, &rows_map)
            .into_iter()
            .map(|row| Indexed {
                sort: row.sort().unwrap_or_default().to_string(),
                cells: cells(doc, &rows_map, &row.id, &kinds),
                id: RowId::stored(&row.id),
            })
            .collect();
        Ok(Self { rows })
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (&RowId, &HashMap<String, Cell>)> {
        self.rows.iter().map(|row| (&row.id, &row.cells))
    }

    pub(crate) fn cells(&self, row: &RowId) -> Option<&HashMap<String, Cell>> {
        self.position(row).map(|at| &self.rows[at].cells)
    }

    pub(crate) fn last(&self) -> Option<&RowId> {
        self.rows.last().map(|row| &row.id)
    }

    pub(crate) fn row_ids(&self) -> Vec<RowId> {
        self.rows.iter().map(|row| row.id.clone()).collect()
    }

    fn position(&self, row: &RowId) -> Option<usize> {
        self.rows.iter().position(|indexed| &indexed.id == row)
    }

    fn key_at(&self, place: Place<&RowId>) -> Result<String, Error> {
        crate::sort_key::at(&self.rows, place, |row| &row.id, |row| Some(&row.sort))
    }

    fn insert(&mut self, sort: String, id: RowId) {
        let index = self
            .rows
            .partition_point(|row| (&row.sort, &row.id) < (&sort, &id));
        let cells = HashMap::new();
        self.rows.insert(index, Indexed { sort, id, cells });
    }

    fn move_to(&mut self, row: &RowId, place: Place<&RowId>) -> Result<String, Error> {
        let at = self.position(row).ok_or(Error::NotFound)?;
        let moved = self.rows.remove(at);
        let sort = match self.key_at(place) {
            Ok(sort) => sort,
            Err(error) => {
                self.rows.insert(at, moved);
                return Err(error);
            }
        };
        let index = self
            .rows
            .partition_point(|row| (&row.sort, &row.id) < (&sort, &moved.id));
        self.rows.insert(
            index,
            Indexed {
                sort: sort.clone(),
                ..moved
            },
        );
        Ok(sort)
    }

    fn remove(&mut self, row: &RowId) {
        if let Some(index) = self.position(row) {
            self.rows.remove(index);
        }
    }

    fn set(&mut self, row: &RowId, field: &FieldId, cell: &Cell) {
        let Some(index) = self.position(row) else {
            return;
        };
        let cells = &mut self.rows[index].cells;
        match cell {
            Cell::Empty => cells.remove(field.as_str()),
            value => cells.insert(field.as_str().to_string(), value.clone()),
        };
    }
}

fn kind_name(kind: FieldKind) -> &'static str {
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
    }
}

fn kind(name: Option<&str>) -> Option<FieldKind> {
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

fn map(doc: &AutoCommit, entry: &ObjId, key: &str) -> Result<ObjId, Error> {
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

fn field(doc: &AutoCommit, block: &BlockId, field: &FieldId) -> Result<(ObjId, FieldKind), Error> {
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
    let (names, ids) = option_names(doc, &field_entry);
    let old_kinds = HashMap::from([(field_id.as_str().to_string(), from)]);
    let mut held = Vec::new();
    for row in model::sorted_in(doc, &rows) {
        if let Some(cell) = cells(doc, &rows, &row.id, &old_kinds).remove(field_id.as_str()) {
            held.push((row.id, cell));
        }
    }
    let texts: Vec<String> = held.iter().map(|(_, cell)| display(cell, &names)).collect();
    let mut by_name = ids.clone();
    if to == FieldKind::Select {
        let fresh: std::collections::BTreeSet<&str> = texts
            .iter()
            .map(|text| text.as_str())
            .filter(|text| !text.is_empty() && !by_name.contains_key(*text))
            .collect();
        if options_len(doc, &field_entry) + fresh.len() > MAX_OPTIONS {
            return Err(Error::TooMany);
        }
    }
    doc.put(&field_entry, KIND, kind_name(to))?;
    if to == FieldKind::Select {
        for text in texts.iter().filter(|text| !text.is_empty()) {
            if !by_name.contains_key(text) {
                let option = add_option(doc, block, field_id, text, (by_name.len() % 10) as u8)?;
                by_name.insert(text.clone(), option.as_str().to_string());
            }
        }
    }
    for ((row, cell), text) in held.into_iter().zip(texts) {
        let value = converted(&cell, &text, to, &by_name);
        let cells_map = map(
            doc,
            &model::child(doc, &rows, &row).ok_or(Error::NotFound)?,
            CELLS,
        )?;
        put_cell(doc, &cells_map, field_id.as_str(), &value)?;
        index.set(&RowId::stored(&row), field_id, &value);
    }
    Ok(())
}

fn option_names(
    doc: &AutoCommit,
    entry: &ObjId,
) -> (HashMap<String, String>, HashMap<String, String>) {
    let Some(options) = model::child(doc, entry, OPTIONS) else {
        return (HashMap::new(), HashMap::new());
    };
    let listed = model::sorted_in(doc, &options);
    let names = listed
        .iter()
        .map(|option| {
            (
                option.id.clone(),
                option.get(NAME).unwrap_or_default().to_string(),
            )
        })
        .collect();
    let ids = listed
        .iter()
        .map(|option| {
            (
                option.get(NAME).unwrap_or_default().to_string(),
                option.id.clone(),
            )
        })
        .collect();
    (names, ids)
}

fn options_len(doc: &AutoCommit, entry: &ObjId) -> usize {
    model::child(doc, entry, OPTIONS).map_or(0, |options| model::sorted_in(doc, &options).len())
}

fn display(cell: &Cell, names: &HashMap<String, String>) -> String {
    match cell {
        Cell::Empty => String::new(),
        Cell::Text(text) | Cell::Date(text) => text.clone(),
        Cell::Number(number) => number.to_string(),
        Cell::Select(option) => names.get(option.as_str()).cloned().unwrap_or_default(),
        Cell::Checkbox(true) => "true".into(),
        Cell::Checkbox(false) => String::new(),
        Cell::Files(_) | Cell::Links(_) => String::new(),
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

pub(crate) fn add_option(
    doc: &mut AutoCommit,
    block: &BlockId,
    field_id: &FieldId,
    name: &str,
    color: u8,
) -> Result<OptionId, Error> {
    let (entry, kind) = field(doc, block, field_id)?;
    if kind != FieldKind::Select {
        return Err(Error::WrongKind);
    }
    let options = map(doc, &entry, OPTIONS)?;
    let siblings = model::sorted_in(doc, &options);
    if siblings.len() >= MAX_OPTIONS {
        return Err(Error::TooMany);
    }
    let last = siblings.last().map(|option| option.id.clone());
    let sort = model::sort_after(&siblings, last.as_deref())?;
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
    let (entry, kind) = field(doc, block, field_id)?;
    if kind != FieldKind::Select {
        return Err(Error::WrongKind);
    }
    let options = map(doc, &entry, OPTIONS)?;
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
    let (entry, kind) = field(doc, block, field_id)?;
    if kind != FieldKind::Select {
        return Err(Error::WrongKind);
    }
    let options = map(doc, &entry, OPTIONS)?;
    let option_entry = model::live_in(doc, &options, option.as_str()).ok_or(Error::NotFound)?;
    let holders: Vec<RowId> = index
        .entries()
        .filter(|(_, cells)| cells.get(field_id.as_str()) == Some(&Cell::Select(option.clone())))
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
) -> Result<(), Error> {
    check_cell(doc, block, field_id, value)?;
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
    if from != FieldKind::Text || kind == FieldKind::Text || !holds_no_value(doc, block, field_id)?
    {
        return Err(Error::WrongKind);
    }
    set_kind(doc, index, block, field_id, kind)?;
    set_cell(doc, index, block, row_id, field_id, value)
}

fn holds_no_value(doc: &AutoCommit, block: &BlockId, field_id: &FieldId) -> Result<bool, Error> {
    let block_entry = entry(doc, block)?;
    let rows = map(doc, &block_entry, ROWS)?;
    let kinds = HashMap::from([(field_id.as_str().to_string(), FieldKind::Text)]);
    Ok(model::sorted_in(doc, &rows)
        .iter()
        .all(|row| !cells(doc, &rows, &row.id, &kinds).contains_key(field_id.as_str())))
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
        let sort = row.get(SORT).unwrap_or_default();
        let entry = model::insert_in(to, &rows, &row.id, &[(SORT, sort)])?;
        let cells_map = to.put_object(&entry, CELLS, ObjType::Map)?;
        for (field, cell) in cells(from, &source_rows, &row.id, &kinds) {
            put_cell(to, &cells_map, &field, &cell)?;
        }
    }
    Ok(())
}

fn valid_date(date: &str) -> bool {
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

fn fields_entry(doc: &AutoCommit, entry: &ObjId, field: &str) -> Option<ObjId> {
    model::child(doc, &model::child(doc, entry, FIELDS)?, field)
}

pub(crate) fn rows(
    doc: &AutoCommit,
    index: &Index,
    block: &BlockId,
    query: &RowQuery,
) -> Result<Rows, Error> {
    let query = &usable(doc, block, query);
    let database = read(doc, block)?.ok_or(Error::NotFound)?;
    let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
    let plain = query.filters.is_empty()
        && query.within.is_none()
        && query.sorts.is_empty()
        && query.search.as_deref().is_none_or(str::is_empty);
    if plain {
        let window = index.rows.iter().skip(query.start).take(query.limit);
        return Ok(Rows {
            count: index.rows.len(),
            rows: window.map(|row| shown(&live, row)).collect(),
            totals: Vec::new(),
            uses: Vec::new(),
        });
    }
    let rows = matching(&database, &live, index, query, true);
    Ok(Rows {
        count: rows.len(),
        rows: rows
            .into_iter()
            .skip(query.start)
            .take(query.limit)
            .map(|row| shown(&live, row))
            .collect(),
        totals: Vec::new(),
        uses: Vec::new(),
    })
}

pub(crate) fn groups(
    doc: &AutoCommit,
    index: &Index,
    block: &BlockId,
    query: &RowQuery,
    field: &FieldId,
) -> Result<Vec<Group>, Error> {
    let query = &usable(doc, block, query);
    let database = read(doc, block)?.ok_or(Error::NotFound)?;
    let grouped = database
        .fields
        .iter()
        .find(|live| &live.id == field)
        .ok_or(Error::NotFound)?;
    if matches!(
        grouped.kind,
        FieldKind::Text | FieldKind::Number | FieldKind::Date
    ) {
        let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
        return Ok(value_groups(&database, &live, index, query, field));
    }
    let values: Vec<Cell> = match grouped.kind {
        FieldKind::Select => std::iter::once(Cell::Empty)
            .chain(grouped.options.iter().map(|o| Cell::Select(o.id.clone())))
            .collect(),
        FieldKind::Checkbox => vec![Cell::Checkbox(false), Cell::Checkbox(true)],
        _ => return Err(Error::WrongKind),
    };
    let positions: HashMap<&str, usize> = grouped
        .options
        .iter()
        .enumerate()
        .map(|(at, option)| (option.id.as_str(), at + 1))
        .collect();
    let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
    let mut counts = vec![0; values.len()];
    let mut rows: Vec<Vec<Row>> = vec![Vec::new(); values.len()];
    for row in matching(&database, &live, index, query, query.limit > 0) {
        let at = match cell(&live, row, field) {
            Some(Cell::Select(option)) => positions.get(option.as_str()).copied(),
            Some(Cell::Checkbox(true)) => Some(1),
            _ => Some(0),
        };
        if let Some(at) = at {
            if counts[at] >= query.start && rows[at].len() < query.limit {
                rows[at].push(shown(&live, row));
            }
            counts[at] += 1;
        }
    }
    Ok(values
        .into_iter()
        .zip(counts)
        .zip(rows)
        .filter(|((value, count), _)| *value != Cell::Empty || *count > 0)
        .map(|((value, count), rows)| Group {
            value,
            count,
            rows,
            totals: Vec::new(),
        })
        .collect())
}

fn usable(doc: &AutoCommit, block: &BlockId, query: &RowQuery) -> RowQuery {
    let kept = |check: Result<(), Error>| check != Err(Error::WrongKind);
    RowQuery {
        sorts: query
            .sorts
            .iter()
            .filter(|sort| kept(check_sort(doc, block, sort)))
            .cloned()
            .collect(),
        filters: query
            .filters
            .iter()
            .filter(|filter| kept(check_filter(doc, block, filter)))
            .cloned()
            .collect(),
        ..query.clone()
    }
}

fn value_groups(
    database: &Database,
    live: &[&FieldId],
    index: &Index,
    query: &RowQuery,
    field: &FieldId,
) -> Vec<Group> {
    let mut groups: Vec<(Cell, usize, Vec<Row>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut empty = (0, Vec::new());
    for row in matching(database, live, index, query, query.limit > 0) {
        let value = match cell(live, row, field) {
            Some(Cell::Text(text)) if !text.is_empty() => Cell::Text(text.clone()),
            Some(Cell::Number(number)) => Cell::Number(*number + 0.0),
            Some(Cell::Date(date)) => Cell::Date(query.unit.start(date)),
            _ => {
                if empty.0 >= query.start && empty.1.len() < query.limit {
                    empty.1.push(shown(live, row));
                }
                empty.0 += 1;
                continue;
            }
        };
        let slot = *at.entry(format!("{value:?}")).or_insert_with(|| {
            groups.push((value, 0, Vec::new()));
            groups.len() - 1
        });
        let (_, count, rows) = &mut groups[slot];
        if *count >= query.start && rows.len() < query.limit {
            rows.push(shown(live, row));
        }
        *count += 1;
    }
    groups.sort_by(|a, b| compare(&a.0, &b.0, &HashMap::new()));
    let named = groups.into_iter().map(|(value, count, rows)| Group {
        value,
        count,
        rows,
        totals: Vec::new(),
    });
    let blank = (empty.0 > 0).then(|| Group {
        value: Cell::Empty,
        count: empty.0,
        rows: empty.1,
        totals: Vec::new(),
    });
    blank.into_iter().chain(named).collect()
}

fn matching<'a>(
    database: &Database,
    live: &[&FieldId],
    index: &'a Index,
    query: &RowQuery,
    sorted: bool,
) -> Vec<&'a Indexed> {
    let cell = |row, field| cell(live, row, field);
    let applies = |field: &FieldId| {
        live.contains(&field)
            && database
                .fields
                .iter()
                .any(|known| known.id == *field && known.kind != FieldKind::Formula)
    };
    let filters: Vec<&Filter> = query
        .filters
        .iter()
        .chain(&query.within)
        .filter(|filter| applies(&filter.field))
        .collect();
    let sorts: Vec<&Sort> = query
        .sorts
        .iter()
        .filter(|sort| sorted && applies(&sort.field))
        .collect();
    let search = query
        .search
        .as_deref()
        .map(str::to_lowercase)
        .filter(|search| !search.is_empty());
    let mut rows: Vec<&Indexed> = index
        .rows
        .iter()
        .filter(|row| {
            filters
                .iter()
                .all(|filter| matches(cell(row, &filter.field), &filter.matches))
        })
        .collect();
    if let Some(search) = search {
        let options: HashMap<&str, String> = database
            .fields
            .iter()
            .flat_map(|field| &field.options)
            .map(|option| (option.id.as_str(), option.name.to_lowercase()))
            .collect();
        rows.retain(|row| {
            live.iter()
                .any(|field| match row.cells.get(field.as_str()) {
                    Some(Cell::Text(text)) => text.to_lowercase().contains(&search),
                    Some(Cell::Select(option)) => options
                        .get(option.as_str())
                        .is_some_and(|name| name.contains(&search)),
                    _ => false,
                })
        });
    }
    let positions: HashMap<&str, usize> = database
        .fields
        .iter()
        .flat_map(|field| &field.options)
        .enumerate()
        .map(|(position, option)| (option.id.as_str(), position))
        .collect();
    for sort in sorts.iter().rev() {
        rows.sort_by(|a, b| match (cell(a, &sort.field), cell(b, &sort.field)) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => {
                let order = compare(a, b, &positions);
                if sort.descending {
                    order.reverse()
                } else {
                    order
                }
            }
        });
    }
    rows
}

pub(crate) fn check_sort(doc: &AutoCommit, block: &BlockId, sort: &Sort) -> Result<(), Error> {
    match field(doc, block, &sort.field)? {
        (_, FieldKind::File | FieldKind::Button | FieldKind::Link) => Err(Error::WrongKind),
        _ => Ok(()),
    }
}

pub(crate) fn check_filter(
    doc: &AutoCommit,
    block: &BlockId,
    filter: &Filter,
) -> Result<(), Error> {
    let (entry, kind) = field(doc, block, &filter.field)?;
    let long = |text: &str| text.chars().count() > MAX_FILTER_TEXT;
    match (kind, &filter.matches) {
        (FieldKind::Button | FieldKind::Link, _) => Err(Error::WrongKind),
        (_, Match::Empty | Match::NotEmpty) => Ok(()),
        (_, Match::IsNot(value)) => check_filter(
            doc,
            block,
            &Filter {
                field: filter.field.clone(),
                matches: Match::Is(value.clone()),
            },
        ),
        (
            FieldKind::Formula,
            Match::Is(Cell::Number(number))
            | Match::Above(Cell::Number(number))
            | Match::Below(Cell::Number(number)),
        ) if number.is_finite() => Ok(()),
        (FieldKind::Formula, Match::Contains(text) | Match::Is(Cell::Text(text))) if long(text) => {
            Err(Error::TooLong)
        }
        (FieldKind::Formula, Match::Contains(_) | Match::Is(Cell::Text(_))) => Ok(()),
        (
            FieldKind::Number,
            Match::Above(Cell::Number(number)) | Match::Below(Cell::Number(number)),
        ) if number.is_finite() => Ok(()),
        (FieldKind::Date, Match::Above(Cell::Date(date)) | Match::Below(Cell::Date(date)))
            if valid_date(date) =>
        {
            Ok(())
        }
        (FieldKind::Text, Match::Contains(text) | Match::Is(Cell::Text(text))) if long(text) => {
            Err(Error::TooLong)
        }
        (FieldKind::Text, Match::Contains(_) | Match::Is(Cell::Text(_))) => Ok(()),
        (FieldKind::Number, Match::Is(Cell::Number(number))) if number.is_finite() => Ok(()),
        (FieldKind::Date, Match::Is(Cell::Date(date))) if valid_date(date) => Ok(()),
        (FieldKind::Date, Match::Between(from, to)) if valid_date(from) && valid_date(to) => Ok(()),
        (FieldKind::Checkbox, Match::Is(Cell::Checkbox(_))) => Ok(()),
        (FieldKind::Select, Match::Is(Cell::Select(option))) => {
            let options = map(doc, &entry, OPTIONS)?;
            model::live_in(doc, &options, option.as_str()).ok_or(Error::NotFound)?;
            Ok(())
        }
        _ => Err(Error::WrongKind),
    }
}

pub(crate) fn search_rows(index: &Index, live: &[&FieldId], only: Option<&[RowId]>) -> Vec<Row> {
    index
        .rows
        .iter()
        .filter(|row| only.is_none_or(|only| only.contains(&row.id)))
        .map(|row| shown(live, row))
        .collect()
}

fn shown(live: &[&FieldId], row: &Indexed) -> Row {
    let mut cells: Vec<(FieldId, Cell)> = live
        .iter()
        .filter_map(|field| Some(((*field).clone(), row.cells.get(field.as_str())?.clone())))
        .collect();
    cells.sort_by(|(a, _), (b, _)| a.cmp(b));
    Row {
        id: row.id.clone(),
        cells,
        computed: Vec::new(),
        links: Vec::new(),
    }
}

fn cell<'a>(live: &[&FieldId], row: &'a Indexed, field: &FieldId) -> Option<&'a Cell> {
    live.contains(&field)
        .then(|| row.cells.get(field.as_str()))
        .flatten()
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
            (FieldKind::Number | FieldKind::Date | FieldKind::Checkbox, ScalarValue::Str(text)) => {
                Cell::Text(text.to_string())
            }
            _ => continue,
        };
        read.insert(field.clone(), cell);
    }
    read
}

pub(crate) fn is_formula(database: &Database, field: &FieldId) -> bool {
    database
        .fields
        .iter()
        .any(|known| known.id == *field && known.kind == FieldKind::Formula)
}

pub(crate) fn by_formula(database: &Database, query: &RowQuery) -> bool {
    query
        .sorts
        .iter()
        .map(|sort| &sort.field)
        .chain(query.filters.iter().map(|filter| &filter.field))
        .chain(query.within.iter().map(|filter| &filter.field))
        .any(|field| is_formula(database, field))
}

fn value_cell(value: &crate::Value) -> Option<Cell> {
    match value {
        crate::Value::Number(number) => Some(Cell::Number(*number)),
        crate::Value::Text(text) if !text.is_empty() => Some(Cell::Text(text.clone())),
        crate::Value::Bool(checked) => Some(Cell::Checkbox(*checked)),
        crate::Value::Blank | crate::Value::Text(_) | crate::Value::Error(_) => None,
    }
}

fn cell_of(row: &Row, field: &FieldId, formula: bool) -> Option<Cell> {
    if formula {
        row.computed
            .iter()
            .find(|(id, _)| id == field)
            .and_then(|(_, value)| value_cell(value))
    } else {
        row.cell(field).cloned()
    }
}

pub(crate) fn formula_matches(database: &Database, row: &Row, query: &RowQuery) -> bool {
    query
        .filters
        .iter()
        .chain(&query.within)
        .filter(|filter| is_formula(database, &filter.field))
        .all(|filter| matches(cell_of(row, &filter.field, true).as_ref(), &filter.matches))
}

pub(crate) fn sort_rows(database: &Database, rows: &mut [Row], sorts: &[Sort]) {
    let positions: HashMap<&str, usize> = database
        .fields
        .iter()
        .flat_map(|field| &field.options)
        .enumerate()
        .map(|(position, option)| (option.id.as_str(), position))
        .collect();
    rows.sort_by(|a, b| {
        for sort in sorts {
            let formula = is_formula(database, &sort.field);
            let order = match (
                cell_of(a, &sort.field, formula),
                cell_of(b, &sort.field, formula),
            ) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => return Ordering::Greater,
                (Some(_), None) => return Ordering::Less,
                (Some(a), Some(b)) => {
                    let order = compare(&a, &b, &positions);
                    if sort.descending {
                        order.reverse()
                    } else {
                        order
                    }
                }
            };
            if order != Ordering::Equal {
                return order;
            }
        }
        Ordering::Equal
    });
}

fn group_key(row: &Row, field: &FieldId, kind: FieldKind, unit: GroupUnit) -> Option<Cell> {
    match (kind, row.cell(field)) {
        (FieldKind::Formula, _) => cell_of(row, field, true),
        (FieldKind::Text, Some(Cell::Text(text))) if !text.is_empty() => {
            Some(Cell::Text(text.clone()))
        }
        (FieldKind::Number, Some(Cell::Number(number))) => Some(Cell::Number(*number + 0.0)),
        (FieldKind::Date, Some(Cell::Date(date))) => Some(Cell::Date(unit.start(date))),
        (FieldKind::Text | FieldKind::Number | FieldKind::Date, _) => None,
        (_, cell) => cell.cloned(),
    }
}

pub(crate) fn group_values(
    database: &Database,
    field: &FieldId,
    rows: &[Row],
    unit: GroupUnit,
) -> Result<Vec<Cell>, Error> {
    let grouped = database
        .fields
        .iter()
        .find(|known| known.id == *field)
        .ok_or(Error::NotFound)?;
    Ok(match grouped.kind {
        FieldKind::Select => std::iter::once(Cell::Empty)
            .chain(
                grouped
                    .options
                    .iter()
                    .map(|option| Cell::Select(option.id.clone())),
            )
            .collect(),
        FieldKind::Checkbox => vec![Cell::Checkbox(false), Cell::Checkbox(true)],
        kind @ (FieldKind::Formula | FieldKind::Text | FieldKind::Number | FieldKind::Date) => {
            let mut found: Vec<Cell> = rows
                .iter()
                .filter_map(|row| group_key(row, field, kind, unit))
                .collect();
            found.sort_by(|a, b| compare(a, b, &HashMap::new()));
            let mut seen = std::collections::HashSet::new();
            found.retain(|value| seen.insert(format!("{value:?}")));
            std::iter::once(Cell::Empty).chain(found).collect()
        }
        _ => return Err(Error::WrongKind),
    })
}

pub(crate) fn member(
    row: &Row,
    field: &FieldId,
    kind: FieldKind,
    unit: GroupUnit,
    group: &Cell,
) -> bool {
    match kind {
        FieldKind::Select | FieldKind::Checkbox => in_group(row.cell(field), group),
        _ => match group {
            Cell::Empty => group_key(row, field, kind, unit).is_none(),
            group => group_key(row, field, kind, unit).as_ref() == Some(group),
        },
    }
}

pub(crate) fn in_group(cell: Option<&Cell>, group: &Cell) -> bool {
    match group {
        Cell::Checkbox(true) => cell == Some(&Cell::Checkbox(true)),
        Cell::Checkbox(false) => cell != Some(&Cell::Checkbox(true)),
        Cell::Empty => !matches!(cell, Some(Cell::Select(_))),
        group => cell == Some(group),
    }
}

pub(crate) fn matches(cell: Option<&Cell>, matches: &Match) -> bool {
    match (matches, cell) {
        (Match::IsNot(value), cell) => !self::matches(cell, &Match::Is(value.clone())),
        (Match::Above(Cell::Number(value)), Some(Cell::Number(stored))) => stored > value,
        (Match::Below(Cell::Number(value)), Some(Cell::Number(stored))) => stored < value,
        (Match::Above(Cell::Date(value)), Some(Cell::Date(stored))) => stored > value,
        (Match::Below(Cell::Date(value)), Some(Cell::Date(stored))) => stored < value,
        (Match::Above(_) | Match::Below(_), _) => false,
        (Match::Empty | Match::Is(Cell::Empty), cell) => cell.is_none(),
        (Match::Is(Cell::Files(files)), cell) if files.is_empty() => cell.is_none(),
        (Match::NotEmpty, cell) => cell.is_some(),
        (Match::Is(Cell::Checkbox(false)), None) => true,
        (Match::Is(Cell::Number(value)), Some(Cell::Number(stored))) => value == stored,
        (Match::Is(value), cell) => cell == Some(value),
        (Match::Contains(part), Some(Cell::Text(text))) => {
            text.to_lowercase().contains(&part.to_lowercase())
        }
        (Match::Contains(_), _) => false,
        (Match::Between(from, to), Some(Cell::Date(date))) => from <= date && date <= to,
        (Match::Between(..), _) => false,
    }
}

fn compare(a: &Cell, b: &Cell, positions: &HashMap<&str, usize>) -> Ordering {
    match (a, b) {
        (Cell::Text(a), Cell::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (Cell::Number(a), Cell::Number(b)) => a.total_cmp(b),
        (Cell::Date(a), Cell::Date(b)) => a.cmp(b),
        (Cell::Checkbox(a), Cell::Checkbox(b)) => a.cmp(b),
        (Cell::Select(a), Cell::Select(b)) => {
            positions.get(a.as_str()).cmp(&positions.get(b.as_str()))
        }
        _ => Ordering::Equal,
    }
}
