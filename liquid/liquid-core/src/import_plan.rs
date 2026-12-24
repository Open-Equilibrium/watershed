use std::collections::{BTreeMap, HashMap, HashSet};

use sha2::{Digest, Sha256};

use crate::csv_file::MAX_IMPORTED_ROWS;
use crate::database::MAX_FIELDS;
use crate::found_kind::{find_most, two_ways};
use crate::paste_fit::{Column, Fit, Linked, Names, Orders};
use crate::store::Store;
use crate::table_import::{
    CellChange, ColumnCheck, ColumnChoice, ColumnMisfit, ColumnTo, ImportCheck, ImportChoices,
    ImportMisfit, ImportPlace, ImportedChange, SameRows, Sheet, SheetCheck, SheetChoices,
    TableImport, WouldStart,
};
use crate::table_paste::{field_change, new_field, numbered_name, same, short_name};
use crate::table_range::{own_given, unique_name, writable};
use crate::typed_text::without_time;
use crate::{
    BlockId, Cell, Database, Error, Field, FieldId, FieldKind, FoundKind, Given, PasteMisfit,
    Permission, Region, Row, RowChange, RowId, RowNames, TableChange, Trigger, Workspace,
    database_query, values,
};

const SAMPLES: usize = 3;
const SHOWN_CHANGES: usize = 200;
const ERRORS: [&str; 8] = [
    "#N/A", "#REF!", "#DIV/0!", "#VALUE!", "#NAME?", "#NULL!", "#NUM!", "#SPILL!",
];

pub(crate) struct ImportPlan {
    pub(crate) check: ImportCheck,
    pub(crate) made: Vec<(BlockId, String)>,
    pub(crate) tables: Vec<TableChange>,
}

struct There {
    database: Database,
    rows: HashMap<RowId, Row>,
}

#[derive(Clone, PartialEq, Eq)]
enum Fate {
    New,
    Of(RowId),
    Stays,
}

struct Taken {
    to: ColumnTo,
    name: String,
    cells: Vec<Given>,
    errors: usize,
    times: usize,
    turned: bool,
    unasked: bool,
    fills_itself: Option<FieldId>,
}

struct Reading<'a> {
    sheet: &'a Sheet,
    choices: SheetChoices,
    there: Option<There>,
    ids: &'a [RowId],
    columns: Vec<Taken>,
    fates: Vec<Fate>,
    check: SheetCheck,
}

#[derive(Default)]
struct Links {
    names: HashMap<BlockId, Names>,
    rows: BTreeMap<BlockId, Vec<RowChange>>,
    added: HashMap<(BlockId, String), RowId>,
}

impl Links {
    fn add(&mut self, table: &BlockId, name: String) -> Result<RowId, Error> {
        let place = (table.clone(), name.clone());
        if let Some(known) = self.added.get(&place) {
            return Ok(known.clone());
        }
        let title = self.names.get(table).and_then(|names| names.title.clone());
        let title = title.ok_or(Error::NotFound)?;
        let row = RowId::new()?;
        let change = RowChange::new(row.clone(), vec![(title, Cell::Text(name))]);
        self.rows.entry(table.clone()).or_default().push(change);
        self.added.insert(place, row.clone());
        Ok(row)
    }
}

impl Reading<'_> {
    fn table(&self) -> &BlockId {
        self.choices.into.as_ref().unwrap_or(&self.sheet.table)
    }

    fn is_new(&self) -> bool {
        self.there.is_none() && self.first().is_some()
    }

    fn first(&self) -> Option<usize> {
        let taken = |it: &Taken| it.to != ColumnTo::LeaveOut;
        self.columns.iter().position(taken)
    }

    fn title(&self) -> Option<usize> {
        let Some(there) = &self.there else {
            return self.first();
        };
        let title = &there.database.title()?.id;
        let named = |it: &Taken| matches!(&it.to, ColumnTo::Field(field) if field == title);
        self.columns.iter().position(named)
    }

    fn names(&self) -> impl Iterator<Item = (&str, &RowId)> {
        let title = self.title().map(|at| self.columns[at].cells.as_slice());
        let rows = title.unwrap_or_default().iter().zip(self.ids);
        let new = rows
            .zip(&self.fates)
            .filter(|(_, fate)| **fate == Fate::New);
        new.filter_map(|((cell, row), _)| Some((cell.filled()?, row)))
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

impl<S: Store> Workspace<S> {
    pub fn check_import(
        &mut self,
        import: &mut TableImport,
        place: Option<&ImportPlace>,
        choices: &ImportChoices,
        region: &Region,
    ) -> Result<ImportCheck, Error> {
        let mut check = self.import_plan(import, place, choices, region)?.check;
        shorten(&mut check);
        Ok(check)
    }

    pub(crate) fn import_plan(
        &mut self,
        import: &mut TableImport,
        place: Option<&ImportPlace>,
        choices: &ImportChoices,
        region: &Region,
    ) -> Result<ImportPlan, Error> {
        for (at, sheet) in import.sheets.iter_mut().enumerate() {
            sheet.follow(choices.sheet(at).and_then(|it| it.separator))?;
        }
        let fits = import.fits(choices);
        let mut plan = ImportPlan {
            check: ImportCheck {
                fits,
                ..ImportCheck::default()
            },
            made: Vec::new(),
            tables: Vec::new(),
        };
        let mut readings = Vec::with_capacity(import.sheets.len());
        for (at, sheet) in import.sheets.iter().enumerate() {
            let own = choices.sheet(at).cloned().unwrap_or_default();
            if place.is_none() && own.into.is_none() {
                return Err(Error::NotFound);
            }
            readings.push(self.import_reading(sheet, own, region, fits)?);
        }
        if !fits {
            plan.check.sheets = readings.into_iter().map(|it| it.check).collect();
            return Ok(plan);
        }
        self.plan_sheets(readings, &mut plan, region)?;
        plan.check.automations = self.would_start(&plan)?;
        plan.check.digest = digest(&plan, region);
        Ok(plan)
    }

    fn import_reading<'a>(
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

    fn plan_sheets(
        &mut self,
        readings: Vec<Reading>,
        plan: &mut ImportPlan,
        region: &Region,
    ) -> Result<(), Error> {
        let mut names: Vec<RowNames> = Vec::new();
        let mut links = Links::default();
        for reading in &readings {
            let table = reading.table();
            if reading.first().is_none() {
                continue;
            }
            if !links.names.contains_key(table) {
                let known = match reading.is_new() {
                    false => self.linked_names(table)?,
                    true => Names {
                        table: reading.sheet.name.clone(),
                        ..Names::default()
                    },
                };
                links.names.insert(table.clone(), known);
            }
            let Some(known) = links.names.get_mut(table) else {
                continue;
            };
            for (name, row) in reading.names() {
                known
                    .rows
                    .entry(name.to_owned())
                    .or_default()
                    .push(row.clone());
            }
            if reading.is_new() {
                let once = known.rows.iter().filter(|(_, rows)| rows.len() == 1);
                names.push(RowNames {
                    table: table.clone(),
                    names: once.map(|(name, _)| name.clone()).collect(),
                });
            }
        }
        let mut found: Vec<Vec<Option<FoundKind>>> = Vec::new();
        for reading in &readings {
            let others = names.iter().filter(|it| it.table != *reading.table());
            let others: Vec<RowNames> = others.cloned().collect();
            let first = reading.first();
            let kinds = reading.columns.iter().enumerate().map(|(at, column)| {
                let tables = if first == Some(at) { &[][..] } else { &others };
                let chosen = reading
                    .choices
                    .columns
                    .get(at)
                    .and_then(|it| it.kind.clone());
                (column.to == ColumnTo::New)
                    .then(|| chosen.unwrap_or_else(|| find_most(&column.cells, region, tables)))
            });
            let kinds: Vec<_> = kinds.collect();
            if let (true, Some(at)) = (reading.is_new(), first)
                && let Some(known) = links.names.get_mut(reading.table())
                && kinds[at]
                    .as_ref()
                    .is_some_and(|it| it.kind == FieldKind::Text)
            {
                known.title = Some(reading.sheet.fields[at][0].clone());
            }
            found.push(kinds);
        }
        for (mut reading, kinds) in readings.into_iter().zip(found) {
            if reading.is_new() {
                let table = (reading.sheet.table.clone(), reading.sheet.name.clone());
                plan.made.push(table);
            }
            let (change, columns) = self.plan_sheet(&mut reading, kinds, &mut links, region)?;
            reading.check.columns = columns;
            plan.check.rows += reading.check.new + reading.check.changed;
            if reading.first().is_some() {
                plan.tables.push(change);
            }
            plan.check.sheets.push(reading.check);
        }
        for (table, rows) in links.rows {
            match plan.tables.iter_mut().find(|it| it.table == table) {
                Some(change) => change.rows.extend(rows),
                None => plan.tables.insert(
                    0,
                    TableChange {
                        rows,
                        ..TableChange::of(table)
                    },
                ),
            }
        }
        plan.tables.retain(|it| {
            let made = plan.made.iter().any(|(table, _)| *table == it.table);
            made || !(it.fields.is_empty() && it.options.is_empty() && it.rows.is_empty())
        });
        Ok(())
    }

    fn plan_sheet(
        &mut self,
        reading: &mut Reading,
        kinds: Vec<Option<FoundKind>>,
        links: &mut Links,
        region: &Region,
    ) -> Result<(TableChange, Vec<ColumnCheck>), Error> {
        let mut change = TableChange::of(reading.table().clone());
        let mut checks = Vec::new();
        let first = reading.first();
        let count = reading.fates.len();
        let mut cells: Vec<Vec<(FieldId, Cell)>> = vec![Vec::new(); count];
        let mut told: Vec<Vec<CellChange>> = vec![Vec::new(); count];
        let known = reading.there.iter().flat_map(|it| &it.database.fields);
        let mut taken: Vec<String> = known.map(|field| field.name.clone()).collect();
        let mut room = MAX_FIELDS.saturating_sub(taken.len());
        for (at, (column, kind)) in reading.columns.iter().zip(kinds).enumerate() {
            let choice = reading.choices.columns.get(at).cloned().unwrap_or_default();
            let field = match (&column.to, kind) {
                (ColumnTo::New, Some(kind)) if room > 0 => {
                    room -= 1;
                    let known: Vec<&str> = taken.iter().map(String::as_str).collect();
                    let name = unique_name(&known, &column.name);
                    taken.push(name.clone());
                    Some((
                        Field {
                            id: reading.sheet.fields[at][0].clone(),
                            found: false,
                            ..new_field(name, kind.clone())?
                        },
                        kind,
                    ))
                }
                (ColumnTo::Field(id), _) => {
                    let mut fields = reading.there.iter().flat_map(|it| &it.database.fields);
                    let field = fields.find(|field| field.id == *id);
                    let field = field.ok_or(Error::NotFound)?.clone();
                    let kind = FoundKind {
                        kind: field.kind,
                        several: field.several,
                        format: field.format.clone(),
                        table: field.link.clone(),
                        unsure: false,
                    };
                    Some((field, kind))
                }
                _ => None,
            };
            let mut check = ColumnCheck {
                name: column.name.clone(),
                samples: samples(&column.cells),
                to: column.to.clone(),
                field: column.name.clone(),
                kind: FieldKind::Text.into(),
                linked: None,
                options: Vec::new(),
                day_first: region.day_first,
                decimal: region.decimal,
                errors: column.errors,
                times: column.times,
                misfit: None,
                fills_itself: column.fills_itself.clone(),
            };
            let Some((field, mut kind)) = field else {
                check.to = ColumnTo::LeaveOut;
                checks.push(check);
                continue;
            };
            let new = column.to == ColumnTo::New;
            check.field = field.name.clone();
            if field.kind == FieldKind::Id {
                check.kind = kind;
                checks.push(check);
                continue;
            }
            if let Some(target) = field
                .link
                .as_ref()
                .filter(|it| !links.names.contains_key(it))
            {
                let names = self.linked_names(target)?;
                links.names.insert(target.clone(), names);
            }
            let orders = orders(column, region);
            (check.day_first, check.decimal) = orders.shown();
            kind.unsure = two_ways(&column.cells, field.kind, region);
            check.kind = kind;
            let linked = field.link.as_ref().and_then(|it| links.names.get(it));
            check.linked = linked.map(|it| it.table.clone());
            let mut planned = Column::of(0, field, new);
            let mut fitted = Vec::with_capacity(count);
            for (row, given) in column.cells.iter().enumerate().take(count) {
                if reading.fates[row] == Fate::Stays {
                    continue;
                }
                let day = (planned.field.kind == FieldKind::Date)
                    .then(|| without_time(given.text.trim()))
                    .flatten();
                let day = day.map(Given::text);
                let given_day = day.as_ref().unwrap_or(given);
                let fit = self.fit((&mut planned, &links.names), given_day, &orders, region)?;
                fitted.push((row, fit));
            }
            check.misfit = misfit(&fitted, column, &planned.field, &links.names, &choice);
            if let Some(misfit) = &mut check.misfit {
                let known: Vec<&str> = taken.iter().map(String::as_str).collect();
                let name = unique_name(&known, &format!("{} (text)", planned.field.name));
                misfit.as_text = (room > 0).then_some(name);
                if misfit.answer == ImportMisfit::AsText && misfit.as_text.is_none() {
                    misfit.answer = ImportMisfit::Empty;
                }
            }
            let answer = check.misfit.as_ref().map(|it| it.answer);
            let link = planned.field.link.clone();
            let mut texts = Vec::new();
            for (row, fit) in fitted {
                let given = &column.cells[row];
                let mut misses = false;
                let value = match fit {
                    Fit::Cell(cell) => cell,
                    Fit::Not(_) => {
                        misses = true;
                        Cell::Empty
                    }
                    Fit::Rows(linked) => {
                        let mut found = Vec::new();
                        for linked in linked {
                            match (linked, &link) {
                                (Linked::Row(row), _) => found.push(row),
                                (Linked::Missing(name), Some(target))
                                    if answer == Some(ImportMisfit::AddRows) =>
                                {
                                    found.push(links.add(target, name)?);
                                }
                                _ => misses = true,
                            }
                        }
                        let found: Vec<&str> = found.iter().map(RowId::as_str).collect();
                        values::holding(FieldKind::Link, true, &values::distinct(found))
                    }
                };
                if misses && answer == Some(ImportMisfit::AsText) {
                    texts.push((row, given.text.clone()));
                }
                if value == Cell::Empty {
                    continue;
                }
                let field = &planned.field;
                if let Fate::Of(id) = &reading.fates[row] {
                    let there = reading.there.as_ref().and_then(|it| it.rows.get(id));
                    let there = there.ok_or(Error::NotFound)?;
                    if same(there.cell(&field.id), &value, field.found) {
                        continue;
                    }
                    told[row].push(CellChange {
                        field: field.name.clone(),
                        kind: field.kind,
                        old: own_given(field, there, region).text,
                        new: match &value {
                            Cell::Number(number) => {
                                Given::number(*number, &field.format, region).text
                            }
                            Cell::Date(day) => day.clone(),
                            Cell::Checkbox(ticked) => ticked.to_string(),
                            _ => given.text.trim().to_owned(),
                        },
                    });
                }
                cells[row].push((field.id.clone(), value));
            }
            check.options = planned.options.iter().map(|it| it.name.clone()).collect();
            change.options.append(&mut planned.options);
            if new {
                let added = !(reading.there.is_none() && first == Some(at));
                let made = field_change(&planned.field, added);
                change.fields.push(crate::FieldChange {
                    found: false,
                    ..made
                });
            }
            if let (false, Some(name)) = (
                texts.is_empty(),
                check.misfit.as_ref().and_then(|it| it.as_text.clone()),
            ) {
                room -= 1;
                taken.push(name.clone());
                let field = Field {
                    id: reading.sheet.fields[at][1].clone(),
                    ..new_field(name.clone(), FieldKind::Text.into())?
                };
                change.fields.push(crate::FieldChange {
                    found: false,
                    ..field_change(&field, true)
                });
                for (row, text) in texts {
                    if matches!(reading.fates[row], Fate::Of(_)) {
                        told[row].push(CellChange {
                            field: name.clone(),
                            kind: FieldKind::Text,
                            old: String::new(),
                            new: text.clone(),
                        });
                    }
                    cells[row].push((field.id.clone(), Cell::Text(text)));
                }
            }
            checks.push(check);
        }
        if first.is_none() {
            reading.fates.fill(Fate::Stays);
        }
        for (row, (cells, told)) in cells.into_iter().zip(told).enumerate() {
            match &reading.fates[row] {
                Fate::New => {
                    reading.check.new += 1;
                    let id = reading.ids[row].clone();
                    change.rows.push(RowChange::new(id, cells));
                }
                Fate::Of(_) if cells.is_empty() => reading.check.same += 1,
                Fate::Of(id) => {
                    reading.check.changed += 1;
                    reading.check.changes.push(ImportedChange {
                        row: label(reading.there.as_ref(), id),
                        cells: told,
                    });
                    change.rows.push(RowChange::of(id.clone(), cells));
                }
                Fate::Stays => {}
            }
        }
        Ok((change, checks))
    }

    fn would_start(&mut self, plan: &ImportPlan) -> Result<Vec<WouldStart>, Error> {
        let mut found = Vec::new();
        for automation in self.automations()? {
            let Some(trigger) = automation.setup.trigger.as_ref().filter(|_| automation.on) else {
                continue;
            };
            let changes = plan.tables.iter().filter(|it| it.table == *trigger.table());
            let rows = changes.flat_map(|it| &it.rows).filter(|row| match trigger {
                Trigger::RowAdded(_) => row.added,
                Trigger::FieldChanged(_, field) => row.cells.iter().any(|(it, _)| it == field),
                Trigger::Clicked(..) => false,
            });
            let rows = rows.count();
            if rows > 0 {
                found.push(WouldStart {
                    rows,
                    at_most: !automation.setup.conditions.is_empty(),
                    name: automation.setup.name,
                });
            }
        }
        Ok(found)
    }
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

fn orders(column: &Taken, region: &Region) -> Orders {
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

fn samples(cells: &[Given]) -> Vec<String> {
    let mut seen = HashSet::new();
    let filled = cells.iter().filter_map(Given::filled);
    let once = filled.filter(|text| seen.insert(*text));
    once.take(SAMPLES).map(str::to_owned).collect()
}

fn misfit(
    fitted: &[(usize, Fit)],
    column: &Taken,
    field: &Field,
    links: &HashMap<BlockId, Names>,
    choice: &ColumnChoice,
) -> Option<ColumnMisfit> {
    let mut problem = None;
    let mut missed: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    let mut count = 0;
    for (row, fit) in fitted {
        match fit {
            Fit::Cell(_) => {}
            Fit::Not(misfit) => {
                problem.get_or_insert_with(|| misfit.clone());
                count += 1;
                missed.push(column.cells[*row].text.trim().to_owned());
            }
            Fit::Rows(linked) => {
                for linked in linked {
                    let known = field.link.as_ref().and_then(|table| links.get(table));
                    let table = || known.map(|it| it.table.clone()).unwrap_or_default();
                    let (name, found) = match linked {
                        Linked::Row(_) => continue,
                        Linked::Missing(name) => {
                            let may_add = known.is_some_and(|it| it.title.is_some());
                            let table = table();
                            (name, PasteMisfit::Missing { table, may_add })
                        }
                        Linked::Several(name) => {
                            let (table, rows) = (table(), Vec::new());
                            (name, PasteMisfit::Several { table, rows })
                        }
                    };
                    if matches!(problem, None | Some(PasteMisfit::Several { .. })) {
                        problem = Some(found);
                    }
                    count += usize::from(seen.insert(name.as_str()));
                    missed.push(name.clone());
                }
            }
        }
    }
    let problem = problem?;
    let mut shown = HashSet::new();
    missed.retain(|text| shown.insert(text.clone()));
    missed.truncate(SAMPLES);
    let may_add = matches!(problem, PasteMisfit::Missing { may_add: true, .. });
    let suggested = match may_add {
        true => ImportMisfit::AddRows,
        false => ImportMisfit::AsText,
    };
    let answer = choice.misfits.unwrap_or(suggested);
    Some(ColumnMisfit {
        problem,
        count,
        examples: missed,
        as_text: None,
        answer: match answer {
            ImportMisfit::AddRows if !may_add => suggested,
            answer => answer,
        },
    })
}

fn label(there: Option<&There>, row: &RowId) -> String {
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

fn digest(plan: &ImportPlan, region: &Region) -> String {
    let mut digest = Sha256::new();
    digest.update(format!("{:?} {region:?}", plan.check));
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) fn shorten(check: &mut ImportCheck) {
    for sheet in &mut check.sheets {
        sheet.changes.truncate(SHOWN_CHANGES);
        sheet.twice.truncate(SHOWN_CHANGES);
        sheet.several.truncate(SHOWN_CHANGES);
    }
}
