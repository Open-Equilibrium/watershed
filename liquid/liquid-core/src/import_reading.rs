use std::collections::{HashMap, HashSet};

use crate::csv_file::MAX_IMPORTED_ROWS;
use crate::paste_fit::Orders;
use crate::store::Store;
use crate::table_import::{ColumnChoice, ColumnTo, SameRows, Sheet, SheetCheck, SheetChoices};
use crate::table_paste::{numbered_name, short_name};
use crate::table_range::writable;
use crate::typed_text::without_time;
use crate::{
    BlockId, Cell, Database, Error, Field, FieldId, FieldKind, Given, Permission, Region, Row,
    RowId, Workspace, database_query,
};

const ERRORS: [&str; 8] = [
    "#N/A", "#REF!", "#DIV/0!", "#VALUE!", "#NAME?", "#NULL!", "#NUM!", "#SPILL!",
];

pub(crate) struct There {
    pub(crate) database: Database,
    pub(crate) rows: HashMap<RowId, Row>,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Fate {
    New,
    Of(RowId),
    Stays,
}

pub(crate) struct Taken {
    pub(crate) to: ColumnTo,
    pub(crate) name: String,
    pub(crate) cells: Vec<Given>,
    pub(crate) errors: usize,
    pub(crate) times: usize,
    pub(crate) turned: bool,
    pub(crate) unasked: bool,
    pub(crate) fills_itself: Option<FieldId>,
}

pub(crate) struct Reading<'a> {
    pub(crate) sheet: &'a Sheet,
    pub(crate) choices: SheetChoices,
    pub(crate) there: Option<There>,
    pub(crate) ids: &'a [RowId],
    pub(crate) columns: Vec<Taken>,
    pub(crate) fates: Vec<Fate>,
    pub(crate) check: SheetCheck,
}

impl Reading<'_> {
    pub(crate) fn table(&self) -> &BlockId {
        self.choices.into.as_ref().unwrap_or(&self.sheet.table)
    }

    pub(crate) fn is_new(&self) -> bool {
        self.there.is_none() && self.first().is_some()
    }

    pub(crate) fn first(&self) -> Option<usize> {
        let taken = |it: &Taken| it.to != ColumnTo::LeaveOut;
        self.columns.iter().position(taken)
    }

    pub(crate) fn title(&self) -> Option<usize> {
        let Some(there) = &self.there else {
            return self.first();
        };
        let title = &there.database.title()?.id;
        let named = |it: &Taken| matches!(&it.to, ColumnTo::Field(field) if field == title);
        self.columns.iter().position(named)
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = (&str, &RowId)> {
        let title = self.title().map(|at| self.columns[at].cells.as_slice());
        let rows = title.unwrap_or_default().iter().zip(self.ids);
        let new = rows
            .zip(&self.fates)
            .filter(|(_, fate)| **fate == Fate::New);
        new.filter_map(|((cell, row), _)| Some((cell.filled()?, row)))
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn import_reading<'a>(
        &mut self,
        sheet: &'a Sheet,
        choices: SheetChoices,
        region: &Region,
        fits: bool,
    ) -> Result<Reading<'a>, Error> {
        let there = match &choices.into {
            Some(table) => Some(self.rows_there(table)?),
            None => None,
        };
        let database = there.as_ref().map(|there| &there.database);
        let rows = &sheet.read.rows;
        let named = choices.named.unwrap_or_else(|| {
            let known = |name: &String| {
                let name = name.trim().to_lowercase();
                let mut fields = database.into_iter().flat_map(|it| &it.fields);
                fields.any(|field| field.name.trim().to_lowercase() == name)
            };
            let first = rows.first();
            first.is_some_and(|row| row.iter().any(known) || looks_like_header(row, region))
        });
        let body = usize::from(named && !rows.is_empty());
        let mut check = SheetCheck {
            name: sheet.name.clone(),
            file: sheet.file.clone(),
            total: sheet.read.total,
            rows: sheet.read.total - body.min(sheet.read.total),
            skip: choices.skip,
            named,
            separator: sheet.read.separator,
            others: sheet.read.others.clone(),
            into: choices.into.clone(),
            id: choices.into.as_ref().unwrap_or(&sheet.table).to_string(),
            table: database.map_or_else(|| sheet.name.clone(), |it| it.name.clone()),
            ..SheetCheck::default()
        };
        let mut columns = Vec::new();
        if fits && !choices.skip && check.rows > 0 {
            let header = named.then(|| rows[0].as_slice());
            columns = targets(header, sheet.fields.len(), &choices.columns, database);
            for (at, column) in columns.iter_mut().enumerate() {
                let cells = rows[body..].iter().map(|row| row[at].as_str());
                let cells: Vec<Given> = cells.map(|text| read_cell(text, column, region)).collect();
                if column.unasked && cells.iter().all(|cell| cell.filled().is_none()) {
                    column.to = ColumnTo::LeaveOut;
                }
                column.cells = cells;
            }
        } else {
            check.rows = if choices.skip { 0 } else { check.rows };
        }
        let mut reading = Reading {
            sheet,
            choices,
            there,
            ids: sheet.rows.get(body..).unwrap_or_default(),
            columns,
            fates: vec![Fate::New; check.rows.min(MAX_IMPORTED_ROWS)],
            check,
        };
        find_rows(&mut reading, region);
        Ok(reading)
    }

    fn rows_there(&mut self, table: &BlockId) -> Result<There, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
        let (_, index) = self.table_index(table)?;
        let mut rows = database_query::search_rows(index, &live, None);
        self.finish_rows(&Permission::Owner, table, &mut rows)?;
        let rows = rows.into_iter().map(|row| (row.id.clone(), row)).collect();
        Ok(There { database, rows })
    }
}

fn looks_like_header(row: &[String], region: &Region) -> bool {
    let mut seen = HashSet::new();
    let filled = row.iter().filter(|cell| !cell.trim().is_empty());
    let named = |cell: &String| {
        let kind = crate::find_kind(&[Given::text(cell.as_str())], region, &[]).kind;
        kind == FieldKind::Text && seen.insert(cell.trim().to_lowercase())
    };
    2 * filled.clone().count() > row.len() && { filled }.all(named)
}

fn read_cell(text: &str, taken: &mut Taken, region: &Region) -> Given {
    let trimmed = text.trim();
    if ERRORS.contains(&trimmed) {
        taken.errors += 1;
        return Given::default();
    }
    if let Some(day) = without_time(trimmed) {
        let day = Given::text(day);
        let mut orders = region.day_orders().into_iter();
        let read = orders.any(|order| region.day(&day, order, true).is_some());
        taken.times += usize::from(read);
    }
    Given::text(text)
}

fn key(field: &Field, given: &Given, orders: &Orders, region: &Region) -> Option<String> {
    let text = given.filled()?;
    match field.kind {
        FieldKind::Number => region
            .number(given, orders.number)
            .map(|it| (it.number + 0.0).to_string()),
        FieldKind::Date => region.day(given, orders.day, true),
        _ => Some(text.to_owned()),
    }
}

fn key_there(field: &Field, row: &Row) -> Option<String> {
    let text = match row.cell(&field.id)? {
        Cell::Number(number) => (number + 0.0).to_string(),
        cell => cell.text(field).trim().to_owned(),
    };
    (!text.is_empty()).then_some(text)
}

fn names_a_row(kind: FieldKind) -> bool {
    matches!(
        kind,
        FieldKind::Id | FieldKind::Text | FieldKind::Number | FieldKind::Date
    )
}

fn targets(
    header: Option<&[String]>,
    width: usize,
    choices: &[ColumnChoice],
    there: Option<&Database>,
) -> Vec<Taken> {
    let mut free: Vec<&Field> = there.iter().flat_map(|it| &it.fields).collect();
    let mut columns = Vec::with_capacity(width);
    for at in 0..width {
        let named = header.map(|names| short_name(&names[at]));
        let named = named.filter(|name| !name.is_empty());
        let choice = choices.get(at).cloned().unwrap_or_default();
        let lower = named.as_ref().map(|name| name.to_lowercase());
        let suggested = free.iter().position(|field| match (&lower, header) {
            (Some(name), _) => field.name.trim().to_lowercase() == *name,
            (None, None) => writable(field.kind) && field.kind != FieldKind::File,
            (None, Some(_)) => false,
        });
        let mut fills_itself = None;
        let to = choice.to.clone().unwrap_or_else(|| {
            let Some(field) = suggested.map(|at| free[at]) else {
                return ColumnTo::New;
            };
            let kept = matches!(field.kind, FieldKind::File | FieldKind::Id);
            if !kept && !writable(field.kind) || field.kind == FieldKind::File {
                fills_itself = Some(field.id.clone());
                return ColumnTo::LeaveOut;
            }
            ColumnTo::Field(field.id.clone())
        });
        if let ColumnTo::Field(id) = &to {
            free.retain(|field| field.id != *id);
        }
        let unasked = choice.to.is_none() && named.is_none();
        let name = choice.name.or(named);
        columns.push(Taken {
            unasked,
            to,
            name: name.unwrap_or_else(|| numbered_name(at)),
            cells: Vec::new(),
            errors: 0,
            times: 0,
            turned: choice.turned,
            fills_itself,
        });
    }
    columns
}

pub(crate) fn orders(column: &Taken, region: &Region) -> Orders {
    let cells: Vec<&Given> = column.cells.iter().collect();
    let orders = Orders::of(&cells, region);
    if column.turned {
        orders.turned(region)
    } else {
        orders
    }
}

fn find_rows(reading: &mut Reading, region: &Region) {
    let (Some(there), columns) = (&reading.there, &reading.columns) else {
        return;
    };
    let mut candidates: Vec<(&Field, &Taken)> = Vec::new();
    for column in columns {
        let ColumnTo::Field(id) = &column.to else {
            continue;
        };
        let field = there.database.fields.iter().find(|field| field.id == *id);
        candidates.extend(
            field
                .filter(|it| names_a_row(it.kind))
                .map(|it| (it, column)),
        );
    }
    candidates.sort_by_key(|(field, _)| field.kind != FieldKind::Id);
    let listed = |field: &Field| {
        let mut listed: HashMap<String, Vec<&RowId>> = HashMap::new();
        for (id, row) in &there.rows {
            if let Some(key) = key_there(field, row) {
                listed.entry(key).or_default().push(id);
            }
        }
        listed
    };
    let keys = |field: &Field, column: &Taken| -> Vec<Option<String>> {
        let orders = orders(column, region);
        let cells = column.cells.iter();
        cells
            .map(|given| key(field, given, &orders, region))
            .collect()
    };
    let chosen = match &reading.choices.same {
        Some(SameRows::AddAll) => None,
        Some(SameRows::By(wanted)) => candidates
            .iter()
            .find(|(field, _)| field.id == *wanted)
            .map(|(field, column)| (*field, listed(field), keys(field, column))),
        None => candidates.iter().find_map(|(field, column)| {
            let listed = listed(field);
            let keys = keys(field, column);
            let distinct: HashSet<&String> = keys.iter().flatten().collect();
            let known = distinct.iter().filter(|key| listed.contains_key(**key));
            let names = listed.values().all(|rows| rows.len() == 1);
            let enough = !distinct.is_empty() && 2 * known.count() >= distinct.len();
            (names && enough).then_some((*field, listed, keys))
        }),
    };
    let Some((field, listed, keys)) = chosen else {
        return;
    };
    let mut last: HashMap<&String, usize> = HashMap::new();
    for (row, key) in keys.iter().enumerate() {
        if let Some(key) = key {
            last.insert(key, row);
        }
    }
    let mut seen = HashSet::new();
    let check = &mut reading.check;
    check.same_by = Some(field.id.clone());
    for (row, key) in keys.iter().enumerate() {
        let Some(key) = key else {
            check.unnamed += 1;
            continue;
        };
        reading.fates[row] = match listed.get(key).map(Vec::as_slice) {
            _ if last[key] != row => {
                if seen.insert(key) {
                    check.twice.push(key.clone());
                }
                Fate::Stays
            }
            None | Some([]) => Fate::New,
            Some([one]) => Fate::Of((*one).clone()),
            Some(_) => {
                check.left += 1;
                check.several.push(key.clone());
                Fate::Stays
            }
        };
    }
}

pub(crate) fn label(there: Option<&There>, row: &RowId) -> String {
    let shown = there.and_then(|there| {
        let row = there.rows.get(row)?;
        let mut fields = there
            .database
            .title()
            .into_iter()
            .chain(&there.database.fields);
        fields.find_map(|field| key_there(field, row))
    });
    shown.unwrap_or_default()
}
