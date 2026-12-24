use std::collections::{BTreeMap, HashMap, HashSet};

use sha2::{Digest, Sha256};

use crate::csv_file::{MAX_IMPORTED_CELLS, MAX_IMPORTED_ROWS};
use crate::database::MAX_FIELDS;
use crate::found_kind::{find_most, number_format, two_ways};
use crate::import_reading::{Fate, Reading, Taken, label, orders};
use crate::paste_fit::{Column, Fit, Linked, Names};
use crate::store::Store;
use crate::table_import::{
    CellChange, ColumnCheck, ColumnChoice, ColumnMisfit, ColumnTo, ImportCheck, ImportChoices,
    ImportMisfit, ImportPlace, ImportedChange, TableImport, WouldStart,
};
use crate::table_paste::{field_change, new_field, same};
use crate::table_range::{own_given, unique_name};
use crate::typed_text::without_time;
use crate::{
    BlockId, Cell, Error, Field, FieldId, FieldKind, FoundKind, Given, PasteMisfit, Region,
    RowChange, RowId, RowNames, TableChange, Trigger, Workspace, values,
};

const SAMPLES: usize = 3;
const SHOWN_CHANGES: usize = 200;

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
            readings.push(self.import_reading(sheet, own, region, fits)?);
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
        let mut found: Vec<Vec<Option<FoundKind>>> = Vec::new();
        for reading in &readings {
            let others = names.iter().filter(|it| it.table != *reading.table());
            let others: Vec<RowNames> = others.cloned().collect();
            let first = reading.first();
            let kinds = reading.columns.iter().enumerate().map(|(at, column)| {
                let tables = if first == Some(at) { &[][..] } else { &others };
                let chosen = reading.choices.columns.get(at);
                let chosen = chosen.and_then(|it| it.kind.clone());
                let chosen = chosen.map(|chosen| match chosen.kind {
                    FieldKind::Number => FoundKind {
                        format: number_format(&column.cells, region),
                        ..chosen
                    },
                    _ => chosen,
                });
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

pub(crate) fn shorten(check: &mut ImportCheck) {
    for sheet in &mut check.sheets {
        sheet.changes.truncate(SHOWN_CHANGES);
        sheet.twice.truncate(SHOWN_CHANGES);
        sheet.several.truncate(SHOWN_CHANGES);
    }
}
