use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use crate::csv_file::MAX_IMPORTED_ROWS;
use crate::paste_fit::Orders;
use crate::store::Store;
use crate::table_import::{ColumnTo, SameRows, Sheet, SheetCheck, SheetChoices};
use crate::table_paste::{numbered_name, short_name};
use crate::table_range::writable;
use crate::typed_text::without_time;
use crate::{
    BlockId, Cell, Database, Error, Field, FieldId, FieldKind, Given, Permission, Region, Row,
    RowId, Workspace, database_query, found_kind, told_name,
};

const ERRORS: [&str; 8] = [
    "#N/A", "#REF!", "#DIV/0!", "#VALUE!", "#NAME?", "#NULL!", "#NUM!", "#SPILL!",
];

const NAMED: usize = 3;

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
    pub(crate) alike: usize,
    pub(crate) cut: bool,
    pub(crate) unasked: bool,
    pub(crate) joins: Option<FieldId>,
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

impl Taken {
    pub(crate) fn read_as(&self, kind: FieldKind) -> Cow<'_, [Given]> {
        if kind != FieldKind::Date || self.times == 0 {
            return Cow::Borrowed(&self.cells);
        }
        let days = self.cells.iter().map(|given| {
            let day = without_time(given.text.trim());
            day.map_or_else(|| given.clone(), Given::text)
        });
        Cow::Owned(days.collect())
    }
}

impl Reading<'_> {
    pub(crate) fn field_of(&self, at: usize) -> Option<&FieldId> {
        match &self.columns[at].to {
            ColumnTo::LeaveOut => None,
            ColumnTo::Field(field) => Some(field),
            ColumnTo::New => {
                let own = self.sheet.fields.get(at).map(|ids| &ids[0]);
                self.columns[at].joins.as_ref().or(own)
            }
        }
    }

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
        (fits, earlier): (bool, &[Reading]),
    ) -> Result<Reading<'a>, Error> {
        let into = choices.into.as_ref();
        let same = |it: &&Reading| into.is_some() && it.choices.into.as_ref() == into;
        let earlier: Vec<&Reading> = earlier.iter().filter(same).collect();
        let there = match &choices.into {
            Some(table) => Some(self.rows_there(table)?),
            None => None,
        };
        let database = there.as_ref().map(|there| &there.database);
        let rows = &sheet.read.rows;
        let known = |name: &String| {
            let name = name.trim().to_lowercase();
            let mut fields = database.into_iter().flat_map(|it| &it.fields);
            fields.any(|field| field.name.trim().to_lowercase() == name)
        };
        let named = (rows.first())
            .is_some_and(|row| row.iter().any(known) || looks_like_header(row, region));
        let body = usize::from(named && !rows.is_empty());
        let mut check = SheetCheck {
            name: sheet.name.clone(),
            file: sheet.file.clone(),
            total: sheet.read.total,
            rows: sheet.read.total - body.min(sheet.read.total),
            named,
            separator: sheet.read.separator,
            others: sheet.read.others.clone(),
            unclosed: sheet.read.unclosed,
            into: choices.into.clone(),
            table: database.map_or_else(|| sheet.name.clone(), |it| it.name.clone()),
            ..SheetCheck::default()
        };
        let mut columns = Vec::new();
        if fits && check.rows > 0 {
            let header = named.then(|| rows[0].as_slice());
            columns = targets(header, sheet.fields.len(), &choices.columns, database)?;
            join_new(&mut columns, &earlier);
            for (at, column) in columns.iter_mut().enumerate() {
                let cells = rows[body..].iter().map(|row| row[at].as_str());
                let cells: Vec<Given> = cells.map(|text| read_cell(text, column, region)).collect();
                if column.unasked && cells.iter().all(|cell| cell.filled().is_none()) {
                    column.to = ColumnTo::LeaveOut;
                }
                column.cells = cells;
            }
            let named_as = |it: &Taken| named && matches!(it.to, ColumnTo::Field(_));
            check.unmatched = there.is_some() && !columns.iter().any(named_as);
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
        find_rows(&mut reading, &earlier, region)?;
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
        let found = crate::find_kind(&[Given::text(cell.as_str())], region, &[]);
        found == FieldKind::Text.into() && seen.insert(cell.trim().to_lowercase())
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

fn too_long(heading: &str) -> bool {
    let words: Vec<&str> = heading.split_whitespace().collect();
    let whole = words.join(" ");
    short_name(&whole) != whole
}

fn targets(
    header: Option<&[String]>,
    width: usize,
    choices: &[Option<ColumnTo>],
    there: Option<&Database>,
) -> Result<Vec<Taken>, Error> {
    let mut free: Vec<&Field> = there.iter().flat_map(|it| &it.fields).collect();
    let mut chosen: Vec<&Field> = Vec::new();
    for choice in choices.iter().take(width) {
        if let Some(ColumnTo::Field(id)) = choice {
            let Some(at) = free.iter().position(|field| field.id == *id) else {
                let twice = chosen.iter().find(|field| field.id == *id);
                let field = told_name::quoted(&twice.ok_or(Error::NotFound)?.name);
                let told = format!("Two columns go into {field}. Leave one of them out.");
                return Err(Error::Refused(told));
            };
            chosen.push(free.remove(at));
        }
    }
    let mut columns = Vec::with_capacity(width);
    for at in 0..width {
        let named = header.map(|names| short_name(&names[at]));
        let named = named.filter(|name| !name.is_empty());
        let choice = choices.get(at).cloned().flatten();
        let lower = named.as_ref().map(|name| name.to_lowercase());
        let exact = |field: &&Field| Some(field.name.trim()) == named.as_deref();
        let suggested = free.iter().position(exact).or_else(|| {
            free.iter().position(|field| match (&lower, header) {
                (Some(name), _) => field.name.trim().to_lowercase() == *name,
                (None, None) => writable(field.kind) && field.kind != FieldKind::File,
                (None, Some(_)) => false,
            })
        });
        let mut fills_itself = None;
        let named_as = |field: &&Field| Some(field.name.trim().to_lowercase()) == lower;
        let filled = suggested.is_none() && chosen.iter().any(named_as);
        let all = || there.iter().flat_map(|it| &it.fields);
        let alike = match all().filter(exact).count() {
            0 => all().filter(named_as).count(),
            same => same,
        };
        let unasked = choice.is_none() && named.is_none();
        let to = choice.unwrap_or_else(|| {
            if filled {
                return ColumnTo::LeaveOut;
            }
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
        columns.push(Taken {
            unasked,
            joins: None,
            to,
            name: named.unwrap_or_else(|| numbered_name(at)),
            cells: Vec::new(),
            errors: 0,
            times: 0,
            alike,
            cut: header.is_some_and(|names| too_long(&names[at])),
            fills_itself,
        });
    }
    Ok(columns)
}

fn join_new(columns: &mut [Taken], earlier: &[&Reading]) {
    let mut made: HashMap<String, &FieldId> = HashMap::new();
    for reading in earlier {
        for (at, column) in reading.columns.iter().enumerate() {
            if let (ColumnTo::New, Some(field)) = (&column.to, reading.field_of(at)) {
                made.entry(column.name.to_lowercase()).or_insert(field);
            }
        }
    }
    for column in columns.iter_mut().filter(|it| it.to == ColumnTo::New) {
        column.joins = made.remove(&column.name.to_lowercase()).cloned();
    }
}

pub(crate) fn orders(
    column: &Taken,
    kind: FieldKind,
    region: &Region,
    agrees: impl Fn(&[Given], &Orders) -> usize,
) -> (Orders, bool) {
    let cells = column.read_as(kind);
    let read = || Orders::of(&cells.iter().collect::<Vec<_>>(), region);
    let two_ways = found_kind::two_ways(&cells, kind, region);
    let (mut orders, mut unsure) = (read(), two_ways);
    if two_ways {
        let other = read().turned(region);
        let (now, turned) = (agrees(&cells, &orders), agrees(&cells, &other));
        unsure = now == turned;
        if turned > now {
            orders = other;
        }
    }
    (orders, unsure)
}

type Listed = HashMap<String, Vec<RowId>>;
type Keyed = (FieldId, Listed, Vec<Option<String>>);

fn keys(
    (field, column): (&Field, &Taken),
    region: &Region,
    listed: Option<&Listed>,
) -> Vec<Option<String>> {
    let read = |cells: &[Given], orders: &Orders| -> Vec<Option<String>> {
        let cells = cells.iter();
        cells.map(|it| key(field, it, orders, region)).collect()
    };
    let known = |cells: &[Given], orders: &Orders| {
        let keys = read(cells, orders).into_iter().flatten();
        listed.map_or(0, |listed| {
            keys.filter(|key| listed.contains_key(key)).count()
        })
    };
    let (orders, _) = orders(column, field.kind, region, known);
    read(&column.read_as(field.kind), &orders)
}

fn column_into<'a>(reading: &'a Reading, field: &Field) -> Option<&'a Taken> {
    let fills = |it: &&Taken| matches!(&it.to, ColumnTo::Field(id) if *id == field.id);
    reading.columns.iter().find(fills)
}

fn listed(field: &Field, there: &There, earlier: &[&Reading], region: &Region) -> Listed {
    let mut listed = Listed::new();
    for (id, row) in &there.rows {
        if let Some(key) = key_there(field, row) {
            listed.entry(key).or_default().push(id.clone());
        }
    }
    for reading in earlier {
        let Some(column) = column_into(reading, field) else {
            continue;
        };
        let keys = keys((field, column), region, Some(&listed));
        for ((key, fate), row) in keys.into_iter().zip(&reading.fates).zip(reading.ids) {
            if let (Some(key), Fate::New) = (key, fate) {
                listed.entry(key).or_default().push(row.clone());
            }
        }
    }
    listed
}

fn refused(reading: &Reading, wanted: &FieldId, there: &There) -> Error {
    let mut fields = there.database.fields.iter();
    let Some(field) = fields.find(|field| field.id == *wanted) else {
        return Error::NotFound;
    };
    let (name, file) = (
        told_name::quoted(&field.name),
        told_name::quoted(&reading.sheet.file),
    );
    Error::Refused(match names_a_row(field.kind) {
        true => format!("No column of {file} goes into {name}, so it cannot tell the same row."),
        false => {
            format!("{name} cannot tell the same row. Choose an ID, Text, Number or Date field.")
        }
    })
}

fn once_on_both_sides(keys: &[Option<String>], listed: &Listed) -> bool {
    let mut seen = HashSet::new();
    let mut known = keys
        .iter()
        .flatten()
        .filter_map(|key| Some((key, listed.get(key)?)));
    known.all(|(key, rows)| rows.len() == 1 && seen.insert(key))
}

fn find_rows(reading: &mut Reading, earlier: &[&Reading], region: &Region) -> Result<(), Error> {
    let Some(there) = reading.there.as_ref().filter(|_| reading.first().is_some()) else {
        return Ok(());
    };
    let named = |field: &&Field| names_a_row(field.kind);
    let fields = there.database.fields.iter();
    let read = |field: &'_ Field| {
        let column = column_into(reading, field)?;
        let listed = listed(field, there, earlier, region);
        let keys = keys((field, column), region, Some(&listed));
        Some((field.id.clone(), listed, keys))
    };
    let title = || there.database.title().filter(named).and_then(read);
    let only_ids = reading.choices.same == Some(SameRows::ById);
    let chosen = match &reading.choices.same {
        Some(SameRows::AddAll) => None,
        Some(SameRows::By(wanted)) => {
            let field = fields.clone().find(|field| field.id == *wanted);
            let chosen = field.filter(named).and_then(read);
            Some(chosen.ok_or_else(|| refused(reading, wanted, there))?)
        }
        None | Some(SameRows::ById) => {
            let id = fields.clone().find(|field| field.kind == FieldKind::Id);
            let id = id.and_then(read);
            let id = id.filter(|(_, _, keys)| keys.iter().any(Option::is_some));
            id.or_else(|| {
                let once = |(_, listed, keys): &(_, _, Vec<_>)| once_on_both_sides(keys, listed);
                title().filter(|_| !only_ids).filter(once)
            })
        }
    };
    let doubles = title().filter(|_| only_ids);
    if let Some(chosen) = chosen {
        same_rows(reading, chosen);
    }
    let Some((_, listed, keys)) = doubles else {
        return Ok(());
    };
    let check = &mut reading.check;
    for (key, fate) in keys.into_iter().zip(&reading.fates) {
        let Some(key) = key.filter(|key| *fate == Fate::New && listed.contains_key(key)) else {
            continue;
        };
        check.doubled += 1;
        if !check.doubles.contains(&key) && check.doubles.len() < NAMED {
            check.doubles.push(key);
        }
    }
    Ok(())
}

fn same_rows(reading: &mut Reading, (field, listed, keys): Keyed) {
    let mut last: HashMap<&String, usize> = HashMap::new();
    for (row, key) in keys.iter().enumerate() {
        if let Some(key) = key {
            last.insert(key, row);
        }
    }
    let mut seen = HashSet::new();
    let mut fields = reading.there.iter().flat_map(|it| &it.database.fields);
    let by_id = fields.any(|it| it.id == field && it.kind == FieldKind::Id);
    let check = &mut reading.check;
    check.same_by = Some(field);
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
            None | Some([]) => {
                check.unknown += usize::from(by_id);
                if by_id && check.unknowns.len() < NAMED {
                    check.unknowns.push(key.clone());
                }
                Fate::New
            }
            Some([one]) => Fate::Of(one.clone()),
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
