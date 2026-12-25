use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

use sha2::{Digest, Sha256};

use crate::csv_file::{MAX_IMPORTED_CELLS, MAX_IMPORTED_ROWS};
use crate::database::MAX_FIELDS;
use crate::found_kind::{find_most, number_format};
use crate::import_reading::{Fate, Reading, Taken, label, orders};
use crate::paste_fit::{Column, Fit, Linked, Names, Orders};
use crate::store::Store;
use crate::table_export::plain;
use crate::table_import::{
    ColumnCheck, ColumnChoice, ColumnMisfit, ColumnTo, ImportCheck, ImportChoices, ImportMisfit,
    ImportPlace, ImportedCell, ImportedChange, TableImport, WouldStart,
};
use crate::table_paste::{field_change, new_field, same};
use crate::table_range::{own_given, unique_name};
use crate::{
    BlockId, Cell, Error, Field, FieldId, FieldKind, FoundKind, Given, PasteMisfit, Region,
    RowChange, RowId, RowNames, TableChange, Trigger, Workspace, values,
};

const SAMPLES: usize = 3;
const SHOWN_CHANGES: usize = 200;
const SHOWN_TEXT: usize = 200;

pub(crate) struct ImportPlan {
    pub(crate) check: ImportCheck,
    pub(crate) made: Vec<(BlockId, String)>,
    pub(crate) tables: Vec<TableChange>,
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

struct Told {
    cell: Cell,
    text: String,
}

struct Joint {
    change: TableChange,
    taken: Vec<String>,
    room: usize,
    columns: HashMap<FieldId, Column>,
    texts: HashMap<FieldId, (FieldId, String)>,
    planned: HashMap<RowId, HashMap<FieldId, Told>>,
    places: HashMap<RowId, usize>,
}

impl Joint {
    fn of(reading: &Reading) -> Self {
        let known = reading.there.iter().flat_map(|it| &it.database.fields);
        let taken: Vec<String> = known.map(|field| field.name.clone()).collect();
        Self {
            change: TableChange::of(reading.table().clone()),
            room: MAX_FIELDS.saturating_sub(taken.len()),
            taken,
            columns: HashMap::new(),
            texts: HashMap::new(),
            planned: HashMap::new(),
            places: HashMap::new(),
        }
    }

    fn unique(&self, name: &str) -> String {
        let known: Vec<&str> = self.taken.iter().map(String::as_str).collect();
        unique_name(&known, name)
    }

    fn take(&mut self, name: &str) {
        self.room -= 1;
        self.taken.push(name.to_owned());
    }

    fn write(&mut self, row: RowChange) -> bool {
        let Some(at) = self.places.get(&row.row) else {
            self.places.insert(row.row.clone(), self.change.rows.len());
            self.change.rows.push(row);
            return true;
        };
        let held = &mut self.change.rows[*at].cells;
        for (field, cell) in row.cells {
            match held.iter_mut().find(|(it, _)| *it == field) {
                Some((_, held)) => *held = cell,
                None => held.push((field, cell)),
            }
        }
        false
    }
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
        let mut fits = import.fits(choices);
        let mut readings = Vec::with_capacity(import.sheets.len());
        for (at, sheet) in import.sheets.iter().enumerate() {
            let own = choices.sheet(at).cloned().unwrap_or_default();
            if place.is_none() && own.into.is_none() {
                return Err(Error::NotFound);
            }
            let reading = self.import_reading(sheet, own, region, (fits, &readings))?;
            readings.push(reading);
        }
        let (mut rows, mut cells) = (0, 0);
        for Reading { check, sheet, .. } in &readings {
            rows += check.rows;
            cells += check.rows * sheet.fields.len();
        }
        fits &= rows <= MAX_IMPORTED_ROWS && cells <= MAX_IMPORTED_CELLS;
        let mut plan = ImportPlan {
            check: ImportCheck {
                fits,
                ..ImportCheck::default()
            },
            made: Vec::new(),
            tables: Vec::new(),
        };
        if !fits {
            plan.check.sheets = readings.into_iter().map(|it| it.check).collect();
            return Ok(plan);
        }
        self.plan_sheets(readings, &mut plan, region)?;
        plan.check.automations = self.would_start(&plan)?;
        plan.check.digest = digest(&plan, region);
        Ok(plan)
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
        let targets: HashSet<&BlockId> = links.names.keys().collect();
        let mut stored: HashSet<BlockId> = HashSet::new();
        for reading in &readings {
            for choice in &reading.choices.columns {
                let chosen = choice.kind.as_ref().and_then(|it| it.table.as_ref());
                if let Some(table) = chosen.filter(|it| !targets.contains(it))
                    && self.database(table)?.is_some()
                {
                    stored.insert(table.clone());
                }
            }
        }
        let there = |table: &BlockId| targets.contains(table) || stored.contains(table);
        let mut found: Vec<Vec<Option<FoundKind>>> = Vec::new();
        for (sheet, reading) in readings.iter().enumerate() {
            let others = names.iter().filter(|it| it.table != *reading.table());
            let others: Vec<RowNames> = others.cloned().collect();
            let first = reading.first();
            let kinds = reading.columns.iter().enumerate().map(|(at, column)| {
                if column.to != ColumnTo::New || column.joins.is_some() {
                    return None;
                }
                let joined = joined(&readings, (sheet, at));
                let mut kinds = joined.iter().filter_map(|(reading, at)| {
                    let choice = reading.choices.columns.get(*at)?;
                    choice.kind.clone()
                });
                let chosen = kinds.find(|it| it.table.as_ref().is_none_or(there));
                let cells = match joined.as_slice() {
                    [_] => Cow::Borrowed(&column.cells),
                    all => {
                        let cells = all.iter().flat_map(|(it, at)| &it.columns[*at].cells);
                        Cow::Owned(cells.cloned().collect())
                    }
                };
                let tables = if first == Some(at) { &[][..] } else { &others };
                Some(match chosen {
                    None => find_most(&cells, region, tables),
                    Some(chosen) if chosen.kind == FieldKind::Number => FoundKind {
                        format: number_format(&cells, region),
                        ..chosen
                    },
                    Some(chosen) => chosen,
                })
            });
            found.push(kinds.collect());
        }
        for (reading, kinds) in readings.iter().zip(&found) {
            if let (true, Some(at)) = (reading.is_new(), reading.first())
                && let Some(known) = links.names.get_mut(reading.table())
                && kinds[at]
                    .as_ref()
                    .is_some_and(|it| it.kind == FieldKind::Text)
            {
                known.title = Some(reading.sheet.fields[at][0].clone());
            }
        }
        let mut joints: Vec<Joint> = Vec::new();
        for (mut reading, kinds) in readings.into_iter().zip(found) {
            if reading.is_new() {
                let table = (reading.sheet.table.clone(), reading.sheet.name.clone());
                plan.made.push(table);
            }
            let known = joints
                .iter()
                .position(|it| it.change.table == *reading.table());
            let mut joint = match known {
                Some(at) => joints.remove(at),
                None => Joint::of(&reading),
            };
            let (columns, rows) =
                self.plan_sheet(&mut reading, kinds, (&mut joint, &mut links), region)?;
            reading.check.columns = columns;
            plan.check.rows += rows;
            if known.is_some() || reading.first().is_some() {
                joints.insert(known.unwrap_or(joints.len()), joint);
            }
            plan.check.sheets.push(reading.check);
        }
        plan.tables = joints.into_iter().map(|it| it.change).collect();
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
        (joint, links): (&mut Joint, &mut Links),
        region: &Region,
    ) -> Result<(Vec<ColumnCheck>, usize), Error> {
        let mut checks = Vec::new();
        let first = reading.first();
        let count = reading.fates.len();
        let mut cells: Vec<Vec<(FieldId, Cell)>> = vec![Vec::new(); count];
        let mut told: Vec<Vec<ImportedCell>> = vec![Vec::new(); count];
        let mut clashes = vec![false; count];
        let mut texts_of: Vec<Vec<(FieldId, Told)>> = Vec::new();
        texts_of.resize_with(count, Vec::new);
        for (at, (column, kind)) in reading.columns.iter().zip(kinds).enumerate() {
            let choice = reading.choices.columns.get(at).cloned().unwrap_or_default();
            let joins = column.joins.as_ref();
            let joined = joins.and_then(|id| joint.columns.get(id));
            let field = match (&column.to, kind) {
                (ColumnTo::New, _) if joins.is_some() => {
                    joined.map(|it| (it.field.clone(), kind_of(&it.field)))
                }
                (ColumnTo::New, Some(kind)) if joint.room > 0 => {
                    let name = joint.unique(&column.name);
                    joint.take(&name);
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
                    let kind = kind_of(&field);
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
            let stored = |row: usize| match &reading.fates[row] {
                Fate::Of(id) => reading.there.as_ref().and_then(|it| it.rows.get(id)),
                _ => None,
            };
            let agrees = |cells: &[Given], orders: &Orders| {
                let cells = cells.iter().enumerate();
                let same = cells.filter(|(row, given)| {
                    let held = stored(*row).and_then(|row| row.cell(&field.id));
                    match held {
                        Some(Cell::Number(held)) => region
                            .number(given, orders.number)
                            .is_some_and(|read| read.number == *held),
                        Some(Cell::Date(held)) => {
                            region.day(given, orders.day, true).as_ref() == Some(held)
                        }
                        _ => false,
                    }
                });
                same.count()
            };
            let (orders, unsure) = orders(column, field.kind, region, agrees);
            (check.day_first, check.decimal) = orders.shown();
            kind.unsure = unsure;
            check.kind = kind;
            let linked = field.link.as_ref().and_then(|it| links.names.get(it));
            check.linked = linked.map(|it| it.table.clone());
            let known = joint.columns.remove(&field.id);
            let again = known.is_some();
            let mut planned = known.unwrap_or_else(|| Column::of(0, field, new));
            let options = planned.options.len();
            let mut fitted = Vec::with_capacity(count);
            for (row, given) in column.read_as(planned.field.kind).iter().enumerate() {
                if row >= count || reading.fates[row] == Fate::Stays {
                    continue;
                }
                let held = stored(row).map(|held| plain(&planned.field, held));
                let exported = held.is_some_and(|held| held == given.text);
                let by_name = matches!(planned.field.kind, FieldKind::Select | FieldKind::Link);
                let fit = match exported && by_name {
                    true => None,
                    false => {
                        let into = (&mut planned, &links.names);
                        let fit = self.fit(into, given, &orders, region)?;
                        Some(fit).filter(|fit| !(exported && matches!(fit, Fit::Not(_))))
                    }
                };
                match (fit, stored(row)) {
                    (Some(fit), _) => fitted.push((row, fit)),
                    (None, Some(held)) => {
                        let held = held.cell(&planned.field.id).cloned();
                        fitted.push((row, Fit::Cell(held.unwrap_or(Cell::Empty))));
                    }
                    (None, None) => {}
                }
            }
            check.misfit = misfit(&fitted, column, &planned.field, &links.names, &choice);
            if let Some(misfit) = &mut check.misfit {
                let known = joint.texts.get(&planned.field.id);
                misfit.as_text = match known {
                    Some((_, name)) => Some(name.clone()),
                    None => (joint.room > 0)
                        .then(|| joint.unique(&format!("{} (text)", planned.field.name))),
                };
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
                let text = match &value {
                    Cell::Number(number) => Given::number(*number, &field.format, region).text,
                    Cell::Date(day) => day.clone(),
                    Cell::Checkbox(ticked) => ticked.to_string(),
                    _ => given.text.trim().to_owned(),
                };
                if let Fate::Of(id) = &reading.fates[row] {
                    let earlier = joint.planned.get(id).and_then(|it| it.get(&field.id));
                    let there = stored(row);
                    let held = match earlier {
                        Some(earlier) => Some(&earlier.cell),
                        None => there.and_then(|it| it.cell(&field.id)),
                    };
                    if same(held, &value, field.found) {
                        continue;
                    }
                    clashes[row] |= earlier.is_some();
                    let old = || there.map(|it| own_given(field, it, region).text);
                    told[row].push(ImportedCell {
                        field: field.name.clone(),
                        kind: field.kind,
                        old: match earlier {
                            Some(earlier) => earlier.text.clone(),
                            None => old().unwrap_or_default(),
                        },
                        new: text.clone(),
                    });
                }
                let cell = value.clone();
                texts_of[row].push((field.id.clone(), Told { cell, text }));
                cells[row].push((field.id.clone(), value));
            }
            let made = &planned.options[options..];
            check.options = made.iter().map(|it| it.name.clone()).collect();
            joint.change.options.extend(made.iter().cloned());
            if new && !again {
                let added = !(reading.there.is_none() && first == Some(at));
                let made = field_change(&planned.field, added);
                joint.change.fields.push(crate::FieldChange {
                    found: false,
                    ..made
                });
            }
            if let (false, Some(name)) = (
                texts.is_empty(),
                check.misfit.as_ref().and_then(|it| it.as_text.clone()),
            ) {
                let known = joint.texts.get(&planned.field.id).map(|(id, _)| id.clone());
                let id = known.clone();
                let field = Field {
                    id: id.unwrap_or_else(|| reading.sheet.fields[at][1].clone()),
                    ..new_field(name.clone(), FieldKind::Text.into())?
                };
                if known.is_none() {
                    joint.take(&name);
                    let texts = (field.id.clone(), name.clone());
                    joint.texts.insert(planned.field.id.clone(), texts);
                    joint.change.fields.push(crate::FieldChange {
                        found: false,
                        ..field_change(&field, true)
                    });
                }
                for (row, text) in texts {
                    if matches!(reading.fates[row], Fate::Of(_)) {
                        told[row].push(ImportedCell {
                            field: name.clone(),
                            kind: FieldKind::Text,
                            old: String::new(),
                            new: text.clone(),
                        });
                    }
                    cells[row].push((field.id.clone(), Cell::Text(text)));
                }
            }
            joint.columns.insert(planned.field.id.clone(), planned);
            checks.push(check);
        }
        if first.is_none() {
            reading.fates.fill(Fate::Stays);
        }
        let title = reading.title();
        let mut rows = 0;
        for (row, (cells, told)) in cells.into_iter().zip(told).enumerate() {
            let id = match &reading.fates[row] {
                Fate::New => reading.ids[row].clone(),
                Fate::Of(id) => id.clone(),
                Fate::Stays => continue,
            };
            let planned = joint.planned.entry(id.clone()).or_default();
            planned.extend(texts_of[row].drain(..));
            if reading.fates[row] == Fate::New {
                reading.check.new += 1;
                rows += usize::from(joint.write(RowChange::new(id, cells)));
                continue;
            }
            if cells.is_empty() {
                reading.check.same += 1;
                continue;
            }
            let named = || title.map(|at| reading.columns[at].cells[row].text.trim().to_owned());
            let label = Some(label(reading.there.as_ref(), &id)).filter(|it| !it.is_empty());
            let label = label.or_else(named).unwrap_or_default();
            reading.check.changed += 1;
            if clashes[row] {
                reading.check.clashes.push(label.clone());
            }
            reading.check.changes.push(ImportedChange {
                row: label,
                cells: told,
            });
            rows += usize::from(joint.write(RowChange::of(id, cells)));
        }
        Ok((checks, rows))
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

fn joined<'a, 'b>(
    readings: &'b [Reading<'a>],
    (sheet, at): (usize, usize),
) -> Vec<(&'b Reading<'a>, usize)> {
    let mut all = vec![(&readings[sheet], at)];
    let field = readings[sheet].field_of(at);
    for reading in &readings[sheet + 1..] {
        let columns = reading.columns.iter();
        let same = columns
            .enumerate()
            .filter(|(_, it)| it.joins.as_ref() == field);
        all.extend(same.map(|(at, _)| (reading, at)));
    }
    all
}

fn kind_of(field: &Field) -> FoundKind {
    FoundKind {
        kind: field.kind,
        several: field.several,
        format: field.format.clone(),
        table: field.link.clone(),
        unsure: false,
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

fn digest(plan: &ImportPlan, region: &Region) -> String {
    let mut digest = Sha256::new();
    digest.update(format!("{:?} {region:?}", plan.check));
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn cut(text: &mut String) {
    if let Some((at, _)) = text.char_indices().nth(SHOWN_TEXT) {
        text.truncate(at);
        text.push('…');
    }
}

pub(crate) fn shorten(check: &mut ImportCheck) {
    for sheet in &mut check.sheets {
        sheet.clashes.truncate(SHOWN_CHANGES);
        sheet.changes.truncate(SHOWN_CHANGES);
        sheet.twice.truncate(SHOWN_CHANGES);
        sheet.several.truncate(SHOWN_CHANGES);
        let changes = sheet.changes.iter_mut().flat_map(|it| &mut it.cells);
        let told = changes.flat_map(|it| [&mut it.old, &mut it.new]);
        told.for_each(cut);
        for column in &mut sheet.columns {
            let misfit = column.misfit.iter_mut().flat_map(|it| &mut it.examples);
            column.samples.iter_mut().chain(misfit).for_each(cut);
        }
    }
}
