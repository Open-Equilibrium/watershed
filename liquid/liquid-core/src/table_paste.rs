use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::clipboard_cells::{Copied, copied, one_change, one_change_of};
use crate::database::MAX_FIELDS;
use crate::paste_fit::{Column, Fit, Linked, Orders};
use crate::paste_questions::{Placed, Plan};
use crate::store::Store;
use crate::table_range::{unique_name, writable};
use crate::{
    Actor, Applied, BlockId, Cell, CellRange, Clipboard, Error, Field, FieldChange, FieldId,
    FieldKind, FoundKind, Given, Origin, Outside, RangeRow, Region, RowChange, RowId, RowNames,
    TableChange, Workspace, find_kind, values,
};

pub(crate) const FIRST_FIELD: &str = "Name";
const LONGEST_NAME: usize = 200;

#[derive(Clone, Debug)]
pub struct Paste {
    pub clipboard: Clipboard,
    pub target: PasteTarget,
    pub region: Region,
    pub answers: Option<Answers>,
}

#[derive(Clone, Debug)]
pub struct PasteTarget {
    pub range: CellRange,
    pub height: usize,
    pub width: usize,
    pub grows: bool,
    pub fill: Vec<(FieldId, Cell)>,
}

impl PasteTarget {
    fn reaching(&self, copied: usize) -> Self {
        let mut seen = HashSet::new();
        let near = self.range.rows.iter().enumerate().take_while(|(at, row)| {
            let wanted = *at < self.height || seen.len() < copied;
            seen.insert(*row);
            wanted
        });
        Self {
            range: CellRange {
                tables: self.range.tables.clone(),
                rows: near.map(|(_, row)| row.clone()).collect(),
            },
            height: self.height,
            width: self.width,
            grows: self.grows,
            fill: self.fill.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answers {
    pub asked: String,
    pub answers: Vec<PasteAnswer>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PasteAnswer {
    Empty,
    AsText,
    AddRows,
    Row(RowId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pasted {
    Asked {
        asked: String,
        questions: Vec<PasteQuestion>,
        rows: usize,
        columns: usize,
        fitting: usize,
    },
    Written(Box<PasteReport>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasteQuestion {
    pub field: String,
    pub problem: PasteMisfit,
    pub count: usize,
    pub examples: Vec<String>,
    pub as_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize)]
pub enum PasteMisfit {
    NoNumber,
    OtherCurrency,
    NoDate,
    NoCheck,
    TooManyOptions,
    TooManyValues,
    FromOutside,
    NoTable,
    NoFile,
    Missing {
        table: String,
        may_add: bool,
    },
    Several {
        table: String,
        rows: Vec<(RowId, String)>,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PasteReport {
    pub applied: Option<Applied>,
    pub rows: usize,
    pub columns: usize,
    pub changed: usize,
    pub added: usize,
    pub fields: Vec<String>,
    pub options: Vec<String>,
    pub linked: Vec<(String, usize)>,
    pub names_skipped: bool,
    pub columns_left: usize,
    pub rows_left: usize,
}

pub(crate) fn same(now: Option<&Cell>, cell: &Cell, found: bool) -> bool {
    let blank = |cell: &Cell| match cell {
        Cell::Empty => true,
        Cell::Checkbox(ticked) => !ticked && !found,
        _ => false,
    };
    match now {
        None => blank(cell),
        Some(now) => now == cell || blank(now) && blank(cell),
    }
}

fn pasted_size(height: usize, width: usize, selected: usize, across: usize) -> (usize, usize) {
    let fits = |span: usize, size| span == 1 || span.is_multiple_of(size);
    if fits(selected, height) && fits(across, width) {
        (height.max(selected), width.max(across))
    } else {
        (height, width)
    }
}

pub(crate) fn short_name(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").chars().take(LONGEST_NAME).collect()
}

fn names_the_fields<'a>(row: &[Given], fields: impl Iterator<Item = Option<&'a str>>) -> bool {
    let mut pairs = row.iter().zip(fields).peekable();
    pairs.peek().is_some()
        && pairs.all(|(cell, name)| {
            name.is_some_and(|name| name.trim().to_lowercase() == cell.text.trim().to_lowercase())
        })
}

impl Clipboard {
    pub fn paste_height(
        &self,
        plain: bool,
        fields: &[String],
        height: usize,
        width: usize,
    ) -> Result<usize, Error> {
        let Copied { rows, named, .. } = copied(self, plain)?;
        if rows.is_empty() || rows[0].is_empty() {
            return Err(Error::NoChange);
        }
        let header = rows.len() > 1
            && rows[0].iter().all(|cell| cell.outside.is_none())
            && named.unwrap_or_else(|| {
                names_the_fields(&rows[0], fields.iter().map(|name| Some(name.as_str())))
            });
        let down = rows.len() - usize::from(header);
        let across = rows[0].len();
        Ok(pasted_size(down, across, height, width).0)
    }
}

pub(crate) fn looks_like_names(rows: &[Vec<Given>], region: &Region) -> bool {
    let Some((first, below)) = rows.split_first().filter(|(_, below)| !below.is_empty()) else {
        return false;
    };
    let mut seen = HashSet::new();
    let plain = |cells: &[Given]| find_kind(cells, region, &[]) == FieldKind::Text.into();
    let named = first.iter().all(|cell| {
        let text = cell.text.trim();
        !text.is_empty() && seen.insert(text.to_lowercase()) && plain(std::slice::from_ref(cell))
    });
    named
        && (0..first.len()).any(|at| {
            let column: Vec<Given> = below.iter().map(|row| row[at].clone()).collect();
            !plain(&column)
        })
}

pub(crate) fn new_field(name: String, found: FoundKind) -> Result<Field, Error> {
    Ok(Field {
        id: FieldId::new()?,
        name,
        kind: found.kind,
        options: Vec::new(),
        formula: String::new(),
        format: found.format,
        link: found.table,
        prefix: String::new(),
        former: Vec::new(),
        brought: Vec::new(),
        several: found.several,
        found: true,
    })
}

impl<S: Store> Workspace<S> {
    pub fn paste_cells_as(
        &mut self,
        actor: Actor,
        origin: Origin,
        paste: &Paste,
        plain: bool,
    ) -> Result<Pasted, Error> {
        let Paste {
            clipboard,
            target,
            region,
            answers,
        } = paste;
        let copied = copied(clipboard, plain)?;
        self.place_cells(actor, origin, copied, target, region, answers.as_ref())
    }

    pub(crate) fn place_cells(
        &mut self,
        actor: Actor,
        origin: Origin,
        copied: Copied,
        target: &PasteTarget,
        region: &Region,
        answers: Option<&Answers>,
    ) -> Result<Pasted, Error> {
        let target = &target.reaching(copied.rows.len());
        let mut plan = self.paste_plan(copied, target, region)?;
        let questions = plan.questions(self)?;
        plan.asked = plan.digest(region, &questions);
        let answers = match answers {
            Some(given) if given.asked == plan.asked && given.answers.len() == questions.len() => {
                given.answers.as_slice()
            }
            _ if questions.is_empty() => &[],
            _ => {
                let missed: HashSet<usize> = plan.missed_rows();
                let rows = plan.targets.len();
                return Ok(Pasted::Asked {
                    asked: plan.asked,
                    questions,
                    rows,
                    columns: plan.counts.columns,
                    fitting: rows - missed.len(),
                });
            }
        };
        let (tables, mut report) = self.paste_changes(plan, &questions, answers, target)?;
        if !tables.is_empty() {
            report.applied = match self.change_tables(actor, origin, tables) {
                Err(Error::NoChange) => None,
                applied => Some(applied?),
            };
        }
        Ok(Pasted::Written(Box::new(report)))
    }

    fn paste_plan(
        &mut self,
        copied: Copied,
        target: &PasteTarget,
        region: &Region,
    ) -> Result<Plan, Error> {
        let Copied {
            mut rows,
            columns: own,
            named,
        } = copied;
        let range = &target.range;
        let there = range.width();
        let even = range.tables.iter().all(|table| table.fields.len() == there);
        if target.height == 0 || target.width == 0 || target.width > there || !even {
            return Err(Error::OutOfRange);
        }
        if range.rows.iter().any(|row| row.table >= range.tables.len()) {
            return Err(Error::OutOfRange);
        }
        if rows.is_empty() || rows[0].is_empty() {
            return Err(Error::NoChange);
        }
        let shown = self.range_shown(range, None)?;
        let grows = target.grows && range.tables.len() == 1;
        let first = &shown[0].database;
        let shown_fields = |at: usize| -> Vec<Option<&Field>> {
            let ids = range.tables[at].fields.iter();
            let known = |id: &FieldId| shown[at].database.fields.iter().find(|it| it.id == *id);
            ids.map(|id| id.as_ref().and_then(known)).collect()
        };
        let empty = grows && self.table_index(&range.tables[0].table)?.1.rows.is_empty();
        let mut names: Option<Vec<Given>> = None;
        let mut counts = PasteReport::default();
        if rows.len() > 1 && rows[0].iter().all(|cell| cell.outside.is_none()) {
            let named = named.unwrap_or_else(|| {
                names_the_fields(
                    &rows[0],
                    shown_fields(0)
                        .into_iter()
                        .map(|field| field.map(|field| field.name.as_str())),
                ) || empty && looks_like_names(&rows, region)
            });
            if named {
                names = Some(rows.remove(0));
                counts.names_skipped = true;
            }
        }
        let (height, width) = (rows.len(), rows[0].len());
        let distinct = range.distinct();
        let selected: HashSet<&RangeRow> = range.rows.iter().take(target.height).collect();
        let (down, across) = if !range.rows.is_empty() && target.height > range.rows.len() {
            (height, width)
        } else {
            pasted_size(height, width, selected.len().max(1), target.width)
        };
        one_change(down, across)?;
        let source: Vec<Vec<&Given>> = (0..width)
            .map(|at| rows.iter().map(|row| &row[at]).collect())
            .collect();
        let mut columns: Vec<Column> = Vec::new();
        let mut places: Vec<Vec<Option<usize>>> = Vec::new();
        for at in 0..range.tables.len() {
            let fields = shown_fields(at).into_iter().take(across);
            places.push(
                fields
                    .map(|field| {
                        let field = field.filter(|field| writable(field.kind))?;
                        columns.push(Column::of(at, field.clone(), false));
                        Some(columns.len() - 1)
                    })
                    .collect(),
            );
        }
        let detect = |at: usize, tables: &[RowNames]| {
            let cells: Vec<Given> = source[at % width].iter().copied().cloned().collect();
            find_kind(&cells, region, tables)
        };
        if grows {
            let (_, index) = self.table_index(&range.tables[0].table)?;
            for (at, place) in places[0].iter().enumerate() {
                let Some(place) = place else { continue };
                let column = &mut columns[*place];
                let field = &mut column.field;
                if field.found
                    && field.kind == FieldKind::Text
                    && field.format.address().is_none()
                    && index.rows.iter().all(|row| {
                        matches!(row.cells.get(field.id.as_str()), None | Some(Cell::Empty))
                    })
                {
                    let found = detect(at, &[]);
                    if found.kind == FieldKind::Number {
                        field.kind = found.kind;
                        field.format = found.format;
                        column.changed = true;
                    }
                }
            }
        }
        let mut taken: Vec<String> = first.fields.iter().map(|it| it.name.clone()).collect();
        let wanted = across.saturating_sub(there);
        let room = match grows {
            true => MAX_FIELDS.saturating_sub(first.fields.len()),
            false => 0,
        };
        counts.columns_left = wanted.saturating_sub(room);
        let mut tables: Option<Vec<RowNames>> = None;
        let lone = empty && first.fields.len() == 1 && first.fields[0].name == FIRST_FIELD;
        let lone = (lone && first.fields[0].kind == FieldKind::Text).then_some(0);
        for at in lone.into_iter().chain(there..there + wanted.min(room)) {
            let from = own
                .get(at)
                .map(|column| self.own_kind(column))
                .transpose()?;
            let found = match from.flatten() {
                Some(found) => found,
                None => {
                    if tables.is_none() {
                        tables = Some(self.names_to_link(&range.tables[0].table)?);
                    }
                    detect(at, tables.as_deref().unwrap_or_default())
                }
            };
            let named = names.as_ref().map(|names| short_name(&names[at].text));
            let named = named.as_deref().filter(|name| !name.is_empty());
            if at < there {
                let column = &mut columns[places[0][at].ok_or(Error::OutOfRange)?];
                let name = named.unwrap_or(FIRST_FIELD).to_owned();
                let id = column.field.id.clone();
                column.changed = name != FIRST_FIELD || found != FieldKind::Text.into();
                column.field = Field {
                    id,
                    ..new_field(name.clone(), found)?
                };
                taken[0] = name;
                continue;
            }
            let numbered = numbered_name(taken.len());
            let known: Vec<&str> = taken.iter().map(String::as_str).collect();
            let name = unique_name(&known, named.unwrap_or(&numbered));
            taken.push(name.clone());
            places[0].push(Some(columns.len()));
            columns.push(Column::of(0, new_field(name, found)?, true));
        }
        counts.columns = places[0].len();
        let mut plan = Plan {
            columns,
            targets: Vec::new(),
            placed: Vec::new(),
            misses: Vec::new(),
            links: HashMap::new(),
            asked: String::new(),
            counts,
        };
        let more = down.saturating_sub(distinct.len());
        plan.counts.rows_left = if grows { 0 } else { more };
        plan.targets = distinct.into_iter().take(down).cloned().map(Some).collect();
        if grows {
            plan.targets.extend((0..more).map(|_| None));
        }
        let orders: Vec<Orders> = source
            .iter()
            .map(|cells| Orders::of(cells, region))
            .collect();
        for row in 0..plan.targets.len() {
            let table = plan.targets[row].as_ref().map_or(0, |row| row.table);
            for at in 0..places[table].len() {
                let Some(column) = places[table][at] else {
                    continue;
                };
                let given = source[at % width][row % height];
                let link = plan.columns[column].field.link.clone();
                if let Some(link) = link.filter(|link| !plan.links.contains_key(link)) {
                    let names = self.linked_names(&link)?;
                    plan.links.insert(link, names);
                }
                let mut orders = orders[at % width];
                if plan.columns[column].field.kind == FieldKind::Number {
                    let [own, other] = region.number_orders();
                    orders.number = if region.number(given, own).is_some() {
                        own
                    } else {
                        other
                    };
                }
                let percent =
                    region.percent_input(&plan.columns[column].field, given, orders.number);
                let given = percent.as_ref().unwrap_or(given);
                let place = (&mut plan.columns[column], &plan.links);
                let fit = self.fit(place, given, &orders, region)?;
                if let (Fit::Not(PasteMisfit::NoFile), Some(target)) = (&fit, &plan.targets[row]) {
                    let field = &plan.columns[column].field;
                    let held = shown[target.table].rows[&target.row].cell(&field.id);
                    if held.is_some_and(|held| held.text(field) == given.text.trim()) {
                        continue;
                    }
                }
                plan.placed.push(Placed {
                    column,
                    row,
                    fit,
                    text: given.text.clone(),
                    outside: given.outside.clone(),
                });
            }
        }
        if grows && first.fields.len() + wanted.min(room) < MAX_FIELDS {
            for column in &mut plan.columns {
                let known: Vec<&str> = taken.iter().map(String::as_str).collect();
                let name = unique_name(&known, &format!("{} (text)", column.field.name));
                column.as_text = Some(name);
            }
        }
        Ok(plan)
    }

    fn paste_changes(
        &mut self,
        plan: Plan,
        questions: &[PasteQuestion],
        answers: &[PasteAnswer],
        target: &PasteTarget,
    ) -> Result<(Vec<TableChange>, PasteReport), Error> {
        let Plan {
            columns,
            targets,
            placed,
            misses,
            links,
            counts: mut report,
            ..
        } = plan;
        let range = &target.range;
        let shown = self.range_shown(range, None)?;
        let mut changes: Vec<TableChange> = range
            .tables
            .iter()
            .map(|table| TableChange::of(table.table.clone()))
            .collect();
        for column in &columns {
            let change = &mut changes[column.table];
            if column.added || column.changed {
                change
                    .fields
                    .push(field_change(&column.field, column.added));
                report.fields.push(column.field.name.clone());
            }
            change.options.extend(column.options.iter().cloned());
            if !column.added && !column.changed {
                let names = column.options.iter().map(|option| option.name.clone());
                report.options.extend(names);
            }
        }
        let mut texts: HashMap<usize, FieldId> = HashMap::new();
        let mut empty: HashSet<(usize, PasteMisfit)> = HashSet::new();
        let mut chosen: HashMap<(usize, String), Option<RowId>> = HashMap::new();
        let mut others: BTreeMap<BlockId, Vec<RowChange>> = BTreeMap::new();
        let mut made: HashMap<(BlockId, String), RowId> = HashMap::new();
        let mut foreign: HashMap<(usize, &str), &Outside> = HashMap::new();
        for placed in &placed {
            if let (Fit::Rows(linked), Some(outside)) = (&placed.fit, &placed.outside) {
                let names = linked.iter().filter_map(|linked| match linked {
                    Linked::Missing(name) => Some(name.as_str()),
                    Linked::Row(_) | Linked::Several(_) => None,
                });
                foreign.extend(names.map(|name| ((placed.column, name), outside)));
            }
        }
        for ((miss, question), answer) in misses.iter().zip(questions).zip(answers) {
            let column = &columns[miss.column];
            match (answer, &miss.problem) {
                (PasteAnswer::Empty, PasteMisfit::Missing { .. } | PasteMisfit::Several { .. }) => {
                    let names = miss.name.iter().chain(&miss.texts);
                    chosen.extend(names.map(|name| ((miss.column, name.clone()), None)));
                }
                (PasteAnswer::Empty, problem) => {
                    empty.insert((miss.column, problem.clone()));
                }
                (PasteAnswer::AsText, problem) => {
                    let refused = matches!(
                        problem,
                        PasteMisfit::Missing { .. } | PasteMisfit::Several { .. }
                    );
                    let name = question.as_text.clone().filter(|_| !refused);
                    let name = name.ok_or(Error::OutOfRange)?;
                    if let Entry::Vacant(entry) = texts.entry(miss.column) {
                        let field = new_field(name.clone(), FieldKind::Text.into())?;
                        entry.insert(field.id.clone());
                        changes[column.table]
                            .fields
                            .push(field_change(&field, true));
                        report.fields.push(name);
                    }
                }
                (PasteAnswer::AddRows, PasteMisfit::Missing { may_add: true, .. }) => {
                    let table = column.field.link.clone().ok_or(Error::NotFound)?;
                    let title = links.get(&table).and_then(|names| names.title.clone());
                    let title = title.ok_or(Error::NotFound)?;
                    for name in &miss.texts {
                        let row = match made.entry((table.clone(), name.clone())) {
                            Entry::Occupied(made) => made.get().clone(),
                            Entry::Vacant(new) => {
                                let row = new.insert(RowId::new()?).clone();
                                others.entry(table.clone()).or_default().push(RowChange {
                                    outside: foreign
                                        .get(&(miss.column, name.as_str()))
                                        .map(|outside| (*outside).clone()),
                                    ..RowChange::new(
                                        row.clone(),
                                        vec![(title.clone(), Cell::Text(name.clone()))],
                                    )
                                });
                                row
                            }
                        };
                        chosen.insert((miss.column, name.clone()), Some(row));
                    }
                }
                (PasteAnswer::Row(row), PasteMisfit::Several { rows, .. })
                    if rows.iter().any(|(known, _)| known == row) =>
                {
                    let name = miss.name.clone().ok_or(Error::NotFound)?;
                    chosen.insert((miss.column, name), Some(row.clone()));
                }
                _ => return Err(Error::OutOfRange),
            }
        }
        let mut cells: Vec<Vec<(FieldId, Cell)>> = targets.iter().map(|_| Vec::new()).collect();
        let mut origins: Vec<Option<Outside>> = vec![None; targets.len()];
        for Placed {
            column: at,
            row,
            fit,
            text,
            outside,
        } in placed
        {
            let column = &columns[at];
            let id = &column.field.id;
            let value = match fit {
                Fit::Cell(cell) => cell,
                Fit::Rows(linked) => {
                    let found = linked.into_iter().filter_map(|linked| match linked {
                        Linked::Row(row) => Some(row),
                        Linked::Missing(name) | Linked::Several(name) => {
                            chosen.get(&(at, name)).cloned().flatten()
                        }
                    });
                    let found: Vec<String> = found.map(|row| row.to_string()).collect();
                    let found = values::distinct(found.iter().map(String::as_str));
                    values::holding(FieldKind::Link, true, &found)
                }
                Fit::Not(problem) => {
                    let stays = problem == PasteMisfit::NoFile;
                    if !empty.contains(&(at, problem)) {
                        let field = texts.get(&at).ok_or(Error::OutOfRange)?;
                        cells[row].push((field.clone(), Cell::Text(text)));
                        if outside.is_some() {
                            origins[row].clone_from(&outside);
                        }
                    }
                    if stays {
                        continue;
                    }
                    Cell::Empty
                }
            };
            let target = targets[row].as_ref();
            let known = target.and_then(|target| shown[target.table].rows.get(&target.row));
            let known = known.filter(|_| !(column.changed || column.added));
            let now = known.and_then(|known| known.cell(id));
            let ends = known.is_some_and(|known| known.is_marked(id))
                && (now.is_some() || value != Cell::Empty);
            if ends || !same(now, &value, column.field.found) {
                if outside.is_some() && value.keeps_copied_text() {
                    origins[row] = outside;
                }
                cells[row].push((id.clone(), value));
            }
        }
        report.rows = targets.len();
        let pasted: HashSet<&FieldId> = columns.iter().map(|column| &column.field.id).collect();
        for ((place, mut cells), outside) in targets.into_iter().zip(cells).zip(origins) {
            match place {
                Some(RangeRow { table, row }) if !cells.is_empty() => {
                    report.changed += 1;
                    changes[table].rows.push(RowChange {
                        outside,
                        ..RowChange::of(row, cells)
                    });
                }
                Some(_) => {}
                None => {
                    report.added += 1;
                    let fill = target.fill.iter();
                    cells.extend(fill.filter(|(field, _)| !pasted.contains(field)).cloned());
                    changes[0].rows.push(RowChange {
                        outside,
                        ..RowChange::new(RowId::new()?, cells)
                    });
                }
            }
        }
        let linked: usize = others.values().map(Vec::len).sum();
        let written = report.rows * report.columns;
        one_change_of(report.rows + linked, written + linked)?;
        let mut before = Vec::new();
        for (table, rows) in others {
            let name = links.get(&table).map(|names| names.table.clone());
            report.linked.push((name.unwrap_or_default(), rows.len()));
            before.push(TableChange {
                rows,
                ..TableChange::of(table)
            });
        }
        changes.retain(|it| !(it.fields.is_empty() && it.options.is_empty() && it.rows.is_empty()));
        before.append(&mut changes);
        Ok((before, report))
    }
}

pub(crate) fn field_change(field: &Field, added: bool) -> FieldChange {
    FieldChange {
        field: field.id.clone(),
        added,
        name: field.name.clone(),
        kind: field.kind,
        several: field.several,
        format: field.format.clone(),
        link: field.link.clone(),
        formula: String::new(),
        found: true,
    }
}

pub(crate) fn numbered_name(taken: usize) -> String {
    format!("Column {}", taken + 1)
}
