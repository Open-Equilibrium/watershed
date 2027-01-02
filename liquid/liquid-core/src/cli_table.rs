use std::collections::{HashMap, HashSet};
use std::fmt::Display;

use liquid_channel::{Failure, MAX_CHANGE_BYTES, MAX_ROWS_PER_CHANGE, ROWS_DEFAULT, ROWS_MAX};
use serde_json::{Map, Value, json};

use crate::cli::{Answer, Call, answer, missing, pick, sorting, usage};
use crate::database::{Database, Field};
use crate::database_query::{Filter, Match, RowQuery, Sort, check_filter, check_sort};
use crate::mutation::Cells;
use crate::role::Scope;
use crate::row_json::{field_json, value_json};
use crate::store::Store;
use crate::{
    BlockId, Cell, Created, Document, Error, FieldId, FieldKind, FieldTotal, LinkedRow, MeantDays,
    MovingDate, Mutation, PageId, Place, Row, RowId, TabSetup, TableEntry, Total, ValueChange,
    Workspace, moving_date, values,
};

const ONE_WAY: &str = "Give the values with --file or in the command, not both.";
const ONE_ROW: &str = "--add and --remove change one row at a time.";

type Titles = HashMap<BlockId, HashMap<String, Option<RowId>>>;

struct Line {
    row: Option<String>,
    cells: Cells,
}

fn wrong_value(field: &Field, value: impl Display) -> Failure {
    Failure::new(
        "bad_value",
        format!("{value} is no value for {}.", field.name),
    )
}

pub(crate) fn settable(kind: FieldKind) -> bool {
    matches!(
        kind,
        FieldKind::Text
            | FieldKind::Date
            | FieldKind::Number
            | FieldKind::Checkbox
            | FieldKind::Select
            | FieldKind::Link
    )
}

fn listed(text: &str) -> Option<Vec<String>> {
    text.starts_with('[')
        .then(|| serde_json::from_str(text).ok())
        .flatten()
}

pub(crate) fn cell_of(field: &Field, text: &str) -> Result<Cell, Failure> {
    let wrong = || wrong_value(field, text);
    Ok(match field.kind {
        FieldKind::Text => Cell::Text(text.to_owned()),
        FieldKind::Date => Cell::Date(crate::stored_date(text).ok_or_else(wrong)?),
        FieldKind::Number => match text.parse::<f64>() {
            Ok(number) if number.is_finite() => Cell::Number(number),
            _ => return Err(wrong()),
        },
        FieldKind::Checkbox => Cell::Checkbox(match text {
            "true" => true,
            "false" => false,
            _ => return Err(wrong()),
        }),
        FieldKind::Select => {
            let named = |name: &str| field.options.iter().find(|option| option.name == name);
            let given = match named(text) {
                Some(option) => vec![option.id.clone()],
                None => listed(text)
                    .and_then(|names| {
                        names
                            .iter()
                            .map(|name| Some(named(name)?.id.clone()))
                            .collect()
                    })
                    .ok_or_else(wrong)?,
            };
            match given.as_slice() {
                [] => Cell::Empty,
                [option] => Cell::Select(option.clone()),
                _ if !field.several => return Err(wrong()),
                _ => Cell::Options(given),
            }
        }
        FieldKind::Id => field.typed_id(text).ok_or_else(wrong)?,
        _ => return Err(unsettable(field)),
    })
}

fn unsettable(field: &Field) -> Failure {
    Failure::new(
        "unsupported",
        format!("The field {} cannot be set from the CLI.", field.name),
    )
}

fn shown_json(field: &Field, row: &Row) -> Value {
    let linked = row.links.iter().find(|(known, _)| *known == field.id);
    match linked {
        Some((_, linked)) => linked
            .iter()
            .map(|row| json!({"id": row.id.to_string(), "name": row.name}))
            .collect(),
        None => field_json(field, row),
    }
}

pub(crate) fn cell_keys(fields: &[Field]) -> impl Fn(&Field) -> String + '_ {
    let mut seen: HashSet<_> = fields.iter().map(|field| field.id.as_str()).collect();
    let mut repeated = HashSet::new();
    for field in fields {
        if !seen.insert(field.name.as_str()) {
            repeated.insert(field.name.as_str());
        }
    }
    move |field| {
        if repeated.contains(field.name.as_str()) {
            field.id.to_string()
        } else {
            field.name.clone()
        }
    }
}

fn row_json(
    table: &BlockId,
    fields: &[&Field],
    row: &Row,
    key: &impl Fn(&Field) -> String,
) -> Value {
    let cells: Map<String, Value> = fields
        .iter()
        .map(|field| (key(field), shown_json(field, row)))
        .filter(|(_, value)| !value.is_null() && value.as_array().is_none_or(|all| !all.is_empty()))
        .collect();
    let mut listed = json!({"id": row.id.to_string(), "cells": cells});
    if row.page {
        listed["page"] = json!(row.page_in(table).to_string());
    }
    if row.comments > 0 {
        listed["comments"] = json!(row.comments);
    }
    if row.outside.is_some_and(crate::OutsideState::withheld) {
        listed["heldBack"] = json!(true);
    }
    listed
}

pub(crate) fn total_named(name: &str) -> Option<Total> {
    Some(match name {
        "sum" => Total::Sum,
        "average" => Total::Average,
        "count" => Total::Count,
        "min" => Total::Min,
        "max" => Total::Max,
        "empty" => Total::Empty,
        "filled" => Total::Filled,
        _ => return None,
    })
}

fn shape_json(database: &Database, setup: &TabSetup) -> Value {
    let named = |field: &FieldId| database.field(field).ok().map(|field| field.name.as_str());
    let sorts = setup.sorts.iter().filter_map(|sort| {
        let order = if sort.descending { "desc" } else { "asc" };
        named(&sort.field).map(|name| format!("{name}:{order}"))
    });
    json!({
        "name": setup.name,
        "layout": setup.layout.word(),
        "group": setup.group.as_ref().and_then(named),
        "date": setup.date.as_ref().and_then(named),
        "sort": sorts.collect::<Vec<_>>(),
        "filters": setup.filters.len(),
    })
}

pub(crate) fn field_named<'a>(database: &'a Database, name: &str) -> Result<&'a Field, Failure> {
    let known = database.fields.iter();
    let known = known.map(|field| (&field.id, field.name.as_str()));
    let field = pick(name, "field", known.collect())?;
    Ok(database.field(field)?)
}

pub(crate) fn readable_field<'a>(
    database: &'a Database,
    hidden: &[FieldId],
    name: &str,
) -> Result<&'a Field, Failure> {
    let field = field_named(database, name)?;
    if hidden.contains(&field.id) {
        return Err(Failure::new(
            "denied",
            format!("The agent's Role does not allow read on {}.", field.name),
        ));
    }
    Ok(field)
}

pub(crate) fn split(pair: &str) -> Result<(&str, &str), Failure> {
    pair.split_once('=')
        .ok_or_else(|| usage(format!("{pair} is not =-separated")))
}

#[derive(Clone, Copy, PartialEq)]
enum Asks {
    Is,
    Not,
    Above,
    Below,
    Between,
    Contains,
}

fn asking(name: &str) -> Option<(&str, Asks)> {
    if let Some(name) = name.strip_suffix('!') {
        return Some((name, Asks::Not));
    }
    let (name, word) = name.rsplit_once(':')?;
    let asks = match word {
        "above" => Asks::Above,
        "below" => Asks::Below,
        "between" => Asks::Between,
        "contains" => Asks::Contains,
        _ => return None,
    };
    Some((name, asks))
}

pub(crate) struct Asked<'a> {
    pub(crate) name: &'a str,
    pub(crate) value: &'a str,
    asks: Asks,
}

impl<'a> Asked<'a> {
    pub(crate) fn of<'f>(
        pair: &'a str,
        fields: impl Iterator<Item = &'f Field> + Clone,
    ) -> Result<Self, Failure> {
        let (whole, value) = split(pair)?;
        let is_id = |name: &str| fields.clone().any(|field| field.id.as_str() == name);
        let named = |name: &str| is_id(name) || fields.clone().any(|field| field.name == name);
        let (name, asks) = match asking(whole) {
            Some((name, asks)) if is_id(name) || !named(whole) => (name, asks),
            Some((name, _)) if named(name) => {
                return Err(Failure::new(
                    "ambiguous",
                    format!(
                        "{pair} can mean the field {whole} or a condition on the field {name}. Give the field's id."
                    ),
                ));
            }
            _ => (whole, Asks::Is),
        };
        Ok(Self { name, value, asks })
    }

    pub(crate) fn compared(
        &self,
        database: &Database,
        field: &Field,
    ) -> Result<Option<Filter>, Failure> {
        if matches!(self.asks, Asks::Is | Asks::Not) {
            if self.value.is_empty() {
                let filter = fitting(database, field, Match::Empty, self.value)?;
                return self.turned(database, filter).map(Some);
            }
            return Ok(None);
        }
        let wrong = || wrong_value(field, self.value);
        let day = |text: &str| crate::stored_date(text.trim()).ok_or_else(wrong);
        let kind = field.kind.value_kind();
        let cell = || match kind {
            FieldKind::Date => Ok(Cell::Date(day(self.value)?)),
            FieldKind::Id => field.typed_id(self.value).ok_or_else(wrong),
            _ => match self.value.trim().parse::<f64>() {
                Ok(number) if number.is_finite() => Ok(Cell::Number(number)),
                _ => Err(wrong()),
            },
        };
        let sized = matches!(
            kind,
            FieldKind::Number | FieldKind::Formula | FieldKind::Date | FieldKind::Id
        );
        let matches = match self.asks {
            Asks::Above if sized => Match::Above(cell()?),
            Asks::Below if sized => Match::Below(cell()?),
            Asks::Between if kind == FieldKind::Date => {
                let days = self.value.split_once("..");
                let (from, until) = days.ok_or_else(|| {
                    let told = format!(
                        "{}:between takes two days such as 2026-12-01..2026-12-31.",
                        field.name
                    );
                    Failure::new("bad_value", told)
                })?;
                Match::Between(day(from)?, day(until)?)
            }
            Asks::Contains
                if matches!(kind, FieldKind::Text | FieldKind::Formula | FieldKind::Id) =>
            {
                Match::Contains(self.value.to_owned())
            }
            _ => {
                let told = format!(
                    "{} is a field of the kind {}. :above and :below compare a number, formula, date or id, :between a date, and :contains a text, formula or id.",
                    field.name,
                    field.kind_name()
                );
                return Err(Failure::new("bad_value", told));
            }
        };
        fitting(database, field, matches, self.value).map(Some)
    }

    pub(crate) fn turned(&self, database: &Database, filter: Filter) -> Result<Filter, Failure> {
        if self.asks != Asks::Not {
            return Ok(filter);
        }
        let matches = match filter.matches {
            Match::Empty => Match::NotEmpty,
            Match::Is(cell @ Cell::Links(_)) | Match::AnyOf(cell) => Match::NoneOf(cell),
            Match::Is(cell) => Match::IsNot(cell),
            Match::Moving(moving) => {
                return Err(Failure::new(
                    "bad_value",
                    format!(
                        "{}!= takes a date such as 2026-12-31, not {}.",
                        self.name,
                        moving.word()
                    ),
                ));
            }
            other => other,
        };
        let filter = Filter { matches, ..filter };
        check_filter(database, &filter)?;
        Ok(filter)
    }
}

pub(crate) fn any_of(field: &Field) -> Field {
    Field {
        several: true,
        ..field.clone()
    }
}

pub(crate) fn moving(field: &Field, text: &str) -> Option<MovingDate> {
    let named = MovingDate::named(text);
    named.filter(|_| field.kind == FieldKind::Date)
}

pub(crate) fn tell_days(listed: &mut Value, meant: &[MeantDays]) {
    if meant.is_empty() {
        return;
    }
    let told = meant.iter().map(|days| {
        json!({
            "field": days.field,
            "is": days.moving.word(),
            "from": days.from,
            "until": days.until,
        })
    });
    listed["dates"] = told.collect();
}

pub(crate) fn fitting(
    database: &Database,
    field: &Field,
    matches: Match,
    text: &str,
) -> Result<Filter, Failure> {
    let filter = Filter {
        field: field.id.clone(),
        matches,
    };
    match check_filter(database, &filter) {
        Ok(()) => Ok(filter),
        Err(Error::WrongKind) => Err(wrong_value(field, text)),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn sorted_by(
    database: &Database,
    field: &Field,
    descending: bool,
) -> Result<Sort, Failure> {
    let sort = Sort {
        field: field.id.clone(),
        descending,
    };
    check_sort(database, &sort).map_err(|_| {
        let told = format!("Rows cannot be sorted by {}.", field.name);
        Failure::new("unsupported", told)
    })?;
    Ok(sort)
}

fn few_enough(rows: usize) -> Result<(), Failure> {
    if rows > MAX_ROWS_PER_CHANGE {
        return Err(Failure::limit(
            "limit",
            format!("One command changes at most {MAX_ROWS_PER_CHANGE} rows."),
            MAX_ROWS_PER_CHANGE,
            None,
        ));
    }
    Ok(())
}

fn small_enough<'a>(sets: impl Iterator<Item = (usize, &'a Cells)>) -> Result<(), Failure> {
    let mut left = MAX_CHANGE_BYTES;
    for (rows, cells) in sets {
        let bytes = serde_json::to_vec(cells).map_or(usize::MAX, |cells| cells.len());
        left = left
            .checked_sub(bytes.saturating_mul(rows))
            .ok_or_else(|| {
                Failure::limit(
                    "limit",
                    format!("One command writes at most {MAX_CHANGE_BYTES} bytes into its rows."),
                    MAX_CHANGE_BYTES,
                    None,
                )
            })?;
    }
    Ok(())
}

fn only<T>(mut items: Vec<T>) -> Result<T, Vec<T>> {
    match items.pop() {
        Some(item) if items.is_empty() => Ok(item),
        Some(item) => {
            items.push(item);
            Err(items)
        }
        None => Err(items),
    }
}

impl<S: Store> Workspace<S> {
    fn row_from(&mut self, table: &BlockId, given: &str) -> Result<RowId, Failure> {
        if let Some(row) = RowId::parse(given)
            && self.table_index(table)?.1.positions.contains_key(&row)
        {
            return Ok(row);
        }
        let named = self.rows_named(table, given)?.into_iter();
        let found = named.map(|row| (row, given.to_owned())).collect();
        pick(given, "row", found)
    }

    fn given_rows(&mut self, call: &Call, table: &BlockId) -> Result<Vec<RowId>, Failure> {
        let mut named = HashSet::new();
        let mut rows = Vec::new();
        for given in call.strings("rows")? {
            let row = self.row_from(table, given)?;
            if named.insert(row.clone()) {
                rows.push(row);
                few_enough(rows.len())?;
            }
        }
        Ok(rows)
    }

    fn lines_of<T>(
        &mut self,
        call: &Call,
        database: &Database,
        text: &str,
        mut taken: impl FnMut(&mut Self, Line) -> Result<T, Failure>,
    ) -> Result<Vec<T>, Failure> {
        let mut titles = Titles::new();
        let mut lines = Vec::new();
        for (at, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            few_enough(lines.len() + 1)?;
            let line = self
                .line_from(call, database, line, &mut titles)
                .and_then(|line| taken(self, line));
            lines.push(line.map_err(|mut failure| {
                failure.error = format!("Line {}: {}", at + 1, failure.error);
                failure
            })?);
        }
        if lines.is_empty() {
            return Err(usage("The file holds no row."));
        }
        Ok(lines)
    }

    fn line_from(
        &mut self,
        call: &Call,
        database: &Database,
        line: &str,
        titles: &mut Titles,
    ) -> Result<Line, Failure> {
        let line: Map<String, Value> =
            serde_json::from_str(line).map_err(|_| usage("This is no JSON object."))?;
        if let Some(other) = line
            .keys()
            .find(|key| !matches!(key.as_str(), "id" | "cells"))
        {
            return Err(usage(format!("A line takes id and cells, not {other}.")));
        }
        let row = match line.get("id") {
            None => None,
            Some(Value::String(id)) => Some(id.clone()),
            Some(_) => return Err(usage("The id of a row is text.")),
        };
        let given = line
            .get("cells")
            .and_then(Value::as_object)
            .ok_or_else(|| usage("A line takes {\"cells\": {field: value}}."))?;
        let mut set = HashSet::new();
        let mut cells = Vec::new();
        for (name, value) in given {
            let field = field_named(database, name)?;
            if !set.insert(&field.id) {
                return Err(usage(format!("{} is given twice.", field.name)));
            }
            let text = match value {
                _ if !settable(field.kind) => return Err(unsettable(field)),
                Value::Null if field.kind == FieldKind::Link => "[]".to_owned(),
                Value::Null => {
                    cells.push((field.id.clone(), Cell::Empty));
                    continue;
                }
                Value::String(text) => text.clone(),
                Value::Number(_) | Value::Bool(_) => value.to_string(),
                Value::Array(_) if matches!(field.kind, FieldKind::Select | FieldKind::Link) => {
                    value.to_string()
                }
                _ => return Err(wrong_value(field, value)),
            };
            let cell = self.given_cell(call, field, &text, titles)?;
            cells.push((field.id.clone(), cell));
        }
        Ok(Line { row, cells })
    }

    fn given_cell(
        &mut self,
        call: &Call,
        field: &Field,
        text: &str,
        titles: &mut Titles,
    ) -> Result<Cell, Failure> {
        if field.kind != FieldKind::Link {
            return cell_of(field, text);
        }
        let wrong = |given: &str| {
            let told = format!("{given} is no row {} can link to.", field.name);
            Failure::new("bad_value", told)
        };
        let target = field.link.as_ref().ok_or_else(|| wrong(text))?;
        if !self.may_read(call, &Scope::Table(target.clone()))? {
            let told = format!(
                "The agent's Role does not allow read on what {} links to.",
                field.name
            );
            return Err(Failure::new("denied", told));
        }
        let given = listed(text).unwrap_or_else(|| vec![text.to_owned()]);
        if values::distinct(given.iter().map(String::as_str)).len() > 1 && !field.several {
            return Err(wrong(text));
        }
        let mut linked = Vec::new();
        for asked in given {
            let (_, index) = self.table_index(target)?;
            let known = RowId::parse(&asked).filter(|row| index.positions.contains_key(row));
            let known = match known {
                Some(row) => Some(row),
                None => match self.rows_named(target, &asked)?.as_slice() {
                    [row] => Some(row.clone()),
                    _ => None,
                },
            };
            let row = match known {
                Some(row) => Some(row),
                None => {
                    if !titles.contains_key(target) {
                        titles.insert(target.clone(), self.rows_by_title(call, target)?);
                    }
                    titles[target].get(&asked).cloned().flatten()
                }
            };
            linked.push(row.ok_or_else(|| wrong(&asked))?);
        }
        Ok(if linked.is_empty() {
            Cell::Empty
        } else {
            Cell::Links(linked)
        })
    }

    fn rows_by_title(
        &mut self,
        call: &Call,
        table: &BlockId,
    ) -> Result<HashMap<String, Option<RowId>>, Failure> {
        let shown = self.database(table)?.ok_or_else(|| missing("Table"))?;
        let hidden = self.hidden_fields(call.permission, table, &shown, &[])?;
        let mut titled = HashMap::new();
        if shown.title().is_none_or(|title| hidden.contains(&title.id)) {
            return Ok(titled);
        }
        for (row, LinkedRow { name, .. }) in self.row_names(call.permission, table, None)? {
            let only = !titled.contains_key(&name);
            titled.insert(name, only.then_some(row));
        }
        Ok(titled)
    }

    fn given_cells(
        &mut self,
        call: &Call,
        database: &Database,
        key: &str,
    ) -> Result<Vec<(FieldId, Cell)>, Failure> {
        let mut titles = Titles::new();
        let mut cells = Vec::new();
        for pair in call.strings(key)? {
            let (name, text) = split(pair)?;
            let field = field_named(database, name)?;
            if field.kind == FieldKind::Id {
                return Err(unsettable(field));
            }
            let values = matches!(field.kind, FieldKind::Select | FieldKind::Link);
            if key != "set" && !(values && field.several) {
                let told = format!("{} holds one value, so it takes --set.", field.name);
                return Err(Failure::new("bad_value", told));
            }
            cells.push((
                field.id.clone(),
                self.given_cell(call, field, text, &mut titles)?,
            ));
        }
        Ok(cells)
    }

    pub(crate) fn readable_tables(&mut self, call: &Call) -> Result<Vec<TableEntry>, Failure> {
        let mut found = Vec::new();
        for table in self.tables()? {
            if self.may_read(call, &Scope::Table(table.id.clone()))? {
                found.push(table);
            }
        }
        Ok(found)
    }

    pub(crate) fn tables_listed(&mut self, call: &Call) -> Answer {
        let mut listed = Vec::new();
        for table in self.readable_tables(call)? {
            let mut item = json!({"id": table.id, "name": table.name, "area": table.area});
            if let Some(page) = self.table_parent(&table)?
                && self.readable_page(call, &page)?
            {
                item["under"] = json!(page);
            }
            listed.push(item);
        }
        Ok(Value::Array(listed))
    }

    pub(crate) fn table_id(&mut self, call: &Call) -> Result<BlockId, Failure> {
        self.table_given(call, call.required("table")?)
    }

    pub(crate) fn table_given(&mut self, call: &Call, given: &str) -> Result<BlockId, Failure> {
        if let Some(table) = BlockId::parse(given)
            && self.table_template(&table)?.is_some()
            && self.may_read(call, &Scope::Table(table.clone()))?
        {
            return Ok(table);
        }
        let tables = self.readable_tables(call)?.into_iter();
        let found = tables.map(|table| (table.id, table.name)).collect();
        pick(given, "Table", found)
    }

    pub(crate) fn table_named(&mut self, call: &Call) -> Result<(BlockId, Database), Failure> {
        let table = self.table_id(call)?;
        let database = self.database(&table)?.ok_or_else(|| missing("Table"))?;
        Ok((table, database))
    }

    pub(crate) fn table_read(&mut self, call: &Call) -> Answer {
        self.scanning(|w| w.table_described(call))
    }

    fn table_described(&mut self, call: &Call) -> Answer {
        let (table, database) = self.table_named(call)?;
        let key = cell_keys(&database.fields);
        let fields: Vec<Value> = database
            .fields
            .iter()
            .map(|field| {
                let mut value = json!({
                    "id": field.id.to_string(),
                    "name": field.name,
                    "kind": field.kind_name(),
                });
                let cell = key(field);
                if cell != field.name {
                    value["cell_key"] = json!(cell);
                }
                if !field.options.is_empty() {
                    value["options"] = json!(
                        field
                            .options
                            .iter()
                            .map(|option| option.name.clone())
                            .collect::<Vec<_>>()
                    );
                    let ids = field.options.iter();
                    let ids = ids.map(|option| (option.id.to_string(), json!(option.name)));
                    value["option_ids"] = Value::Object(ids.collect());
                }
                if !field.prefix.is_empty() {
                    value["prefix"] = json!(field.prefix);
                }
                if matches!(field.kind, FieldKind::Select | FieldKind::Link) {
                    value["several"] = json!(field.several);
                }
                if let Some(target) = &field.link {
                    value["table"] = json!(target.to_string());
                }
                if !field.formula.is_empty() {
                    value["formula"] = json!(field.formula);
                }
                value
            })
            .collect();
        let mut views = Vec::new();
        let mut boards = Vec::new();
        let mut seen: HashSet<PageId> = HashSet::new();
        let mut pages: Vec<PageId> = Vec::new();
        let joined = self.joined_views(&table)?;
        for (page, _) in self.table_views(&table)?.into_iter().chain(joined) {
            if seen.insert(page.clone()) && self.readable_page(call, &page)? {
                pages.push(page);
            }
        }
        for page in pages {
            let shown = Document::Page(page.clone());
            let on_page = match self.visiting(shown, |w| w.views(&page, 0, usize::MAX)) {
                Err(Error::NotFound) => continue,
                other => other?,
            };
            for view in on_page {
                if !view.tables().contains(&table) {
                    continue;
                }
                let plan = match view.joined {
                    Some(_) => Some(self.joined_plan(call.permission, &page, &view.id)?),
                    None => None,
                };
                let shown = plan.as_ref().map_or(&database, |plan| &plan.database);
                let tabs = view.tabs.iter().map(|tab| shape_json(shown, &tab.setup));
                let tabs: Vec<Value> = tabs.collect();
                let mut listed = json!({
                    "id": view.id.to_string(),
                    "page": page.to_string(),
                    "title": view.title,
                    "tabs": tabs,
                });
                if let Some(plan) = plan {
                    let names = plan.shown.tables.iter().map(|table| table.name.as_str());
                    listed["tables"] = names.collect();
                    listed["incomplete"] = json!(plan.shown.incomplete);
                }
                views.push(listed);
                boards.extend(self.boards_described(call, &page, &view)?);
            }
        }
        let (_, opened) = self.table_view(call.permission, &table)?;
        let tabs: Vec<_> = opened
            .tabs
            .iter()
            .map(|tab| shape_json(&database, &tab.setup))
            .collect();
        let mut described = json!({
            "tabs": tabs,
            "id": table.to_string(),
            "name": database.name,
            "fields": fields,
            "views": views,
            "boards": boards,
        });
        if let Some(template) = database.page_template {
            described["page_template"] = if self.readable_page(call, &template)? {
                json!({
                    "id": template.to_string(),
                    "title": self.any_page(&template).map(|(_, title)| title),
                })
            } else if self.read_when_deleted(call, &template)? {
                json!({"deleted": true})
            } else {
                json!({"unavailable": true})
            };
        }
        Ok(described)
    }

    pub(crate) fn table_template_set(&mut self, call: &mut Call) -> Answer {
        let (table, _) = self.table_named(call)?;
        let template = match (call.text("template")?, call.is_set("none")?) {
            (Some(given), false) => Some(self.template_id(call, given)?),
            (None, true) => None,
            _ => return Err(usage("Give either --template <template> or --none.")),
        };
        let set = Mutation::SetPageTemplate {
            block: table,
            template,
        };
        Ok(answer(&self.write_as(call, set)?))
    }

    pub(crate) fn table_filter(
        &mut self,
        call: &Call,
        (database, hidden): (&Database, &[FieldId]),
        pair: &str,
    ) -> Result<Filter, Failure> {
        let asked = Asked::of(pair, database.fields.iter())?;
        let field = any_of(readable_field(database, hidden, asked.name)?);
        if let Some(filter) = asked.compared(database, &field)? {
            return Ok(filter);
        }
        let matches = match moving(&field, asked.value) {
            Some(moving) => Match::Moving(moving),
            None => Match::of(self.given_cell(call, &field, asked.value, &mut Titles::new())?),
        };
        asked.turned(database, fitting(database, &field, matches, asked.value)?)
    }

    pub(crate) fn rows_listed(&mut self, call: &Call) -> Answer {
        let (table, database) = self.table_named(call)?;
        let holds = format!("A page holds at most {ROWS_MAX} rows.");
        let window = call.window("table rows", holds, ROWS_MAX, ROWS_DEFAULT)?;
        let hidden = self.hidden_fields(call.permission, &table, &database, &[])?;
        let mut filters = Vec::new();
        for pair in call.strings("where")? {
            filters.push(self.table_filter(call, (&database, &hidden), pair)?);
        }
        let mut sorts = Vec::new();
        for spec in call.strings("sort")? {
            let (name, descending) = sorting(spec)?;
            let field = readable_field(&database, &hidden, name)?;
            sorts.push(sorted_by(&database, field, descending)?);
        }
        let chosen = call.strings("field")?;
        let fields: Vec<&Field> = if chosen.is_empty() {
            let shown = |field: &&Field| !hidden.contains(&field.id);
            database.fields.iter().filter(shown).collect()
        } else {
            chosen
                .into_iter()
                .map(|name| readable_field(&database, &hidden, name))
                .collect::<Result<_, _>>()?
        };
        let mut totals = Vec::new();
        let mut totalled = Vec::new();
        for spec in call.strings("total")? {
            let (name, total) = spec.rsplit_once(':').unwrap_or((spec, ""));
            let total = total_named(total).ok_or_else(|| {
                usage("--total takes field:sum, average, count, min, max, empty or filled.")
            })?;
            totalled.push(spec);
            totals.push(FieldTotal {
                field: readable_field(&database, &hidden, name)?.id.clone(),
                total,
            });
        }
        let query = RowQuery {
            sorts,
            filters,
            start: window.start,
            search: call.text("search")?.map(str::to_owned),
            totals,
            ..RowQuery::with_limit(window.limit)
        };
        let page = self.rows_for(call.permission, &table, &query)?;
        let key = cell_keys(&database.fields);
        let rows = page
            .rows
            .iter()
            .map(|row| row_json(&table, &fields, row, &key));
        let mut listed = json!({
            "rows": rows.collect::<Vec<_>>(),
            "count": page.count,
        });
        window.mark(&mut listed, window.end() < page.count);
        if !totalled.is_empty() {
            let shown = page.totals.iter().map(|(_, value)| value_json(value));
            listed["totals"] = totalled
                .into_iter()
                .map(str::to_owned)
                .zip(shown)
                .collect::<Map<_, _>>()
                .into();
        }
        let withheld = database
            .fields
            .iter()
            .filter(|field| hidden.contains(&field.id));
        let withheld: Vec<_> = withheld.map(key).collect();
        if !withheld.is_empty() {
            listed["hidden"] = json!(withheld);
        }
        let meant = moving_date::meant(&database, &query.filters, self.today());
        tell_days(&mut listed, &meant);
        Ok(listed)
    }

    pub(crate) fn row_add(&mut self, call: &mut Call) -> Answer {
        let (block, database) = self.table_named(call)?;
        let set = self.given_cells(call, &database, "set")?;
        let rows = match call.text("text")? {
            Some(_) if !set.is_empty() => return Err(usage(ONE_WAY)),
            Some(text) => self.lines_of(call, &database, text, |w, line| match line.row {
                Some(given) => {
                    w.row_from(&block, &given)?;
                    Err(usage("row add makes the ids of its rows itself."))
                }
                None => Ok(line.cells),
            })?,
            None => vec![set],
        };
        small_enough(rows.iter().map(|cells| (1, cells)))?;
        let add = match only(rows) {
            Ok(cells) => Mutation::AddRow {
                block,
                place: Place::Last,
                cells,
            },
            Err(rows) => Mutation::AddRows { block, rows },
        };
        let applied = self.write_as(call, add)?;
        let mut added = answer(&applied);
        match &applied.created {
            Some(Created::Row(row)) => added["row"] = json!(row.to_string()),
            Some(Created::Rows(rows)) => {
                added["rows"] = rows.iter().map(ToString::to_string).collect();
            }
            _ => {}
        }
        Ok(added)
    }

    pub(crate) fn row_set(&mut self, call: &mut Call) -> Answer {
        let (block, database) = self.table_named(call)?;
        let given = self.given_rows(call, &block)?;
        let set = self.given_cells(call, &database, "set")?;
        let mut values = Vec::new();
        for (field, add) in self.given_cells(call, &database, "add")? {
            let remove = Cell::Empty;
            values.push(ValueChange { field, add, remove });
        }
        for (field, remove) in self.given_cells(call, &database, "remove")? {
            let add = Cell::Empty;
            values.push(ValueChange { field, add, remove });
        }
        let mut sets: Vec<(Vec<RowId>, Cells)> = match call.text("text")? {
            Some(_) if !given.is_empty() || !set.is_empty() || !values.is_empty() => {
                return Err(usage(ONE_WAY));
            }
            Some(text) => {
                let mut named = HashSet::new();
                self.lines_of(call, &database, text, |w, line| {
                    let given = line
                        .row
                        .ok_or_else(|| usage("Each line of row set takes the id of its row."))?;
                    let row = w.row_from(&block, &given)?;
                    if !named.insert(row.clone()) {
                        return Err(usage(format!("The row {given} has a line already.")));
                    }
                    Ok((vec![row], line.cells))
                })?
            }
            None if given.is_empty() => return Err(usage("row set takes at least one row.")),
            None => vec![(given, set)],
        };
        small_enough(sets.iter().map(|(rows, cells)| (rows.len(), cells)))?;
        if sets.iter().all(|(_, cells)| cells.is_empty()) && values.is_empty() {
            return Ok(Value::Null);
        }
        let set = match sets.as_mut_slice() {
            [(rows, cells)] if rows.len() == 1 => {
                let (row, cells) = (rows.remove(0), std::mem::take(cells));
                if values.is_empty() {
                    Mutation::SetCells { block, row, cells }
                } else {
                    Mutation::ChangeValues {
                        block,
                        row,
                        cells,
                        values,
                    }
                }
            }
            _ if !values.is_empty() => return Err(usage(ONE_ROW)),
            _ => Mutation::SetRows {
                block,
                sets,
                placed: None,
            },
        };
        Ok(answer(&self.write_as(call, set)?))
    }

    pub(crate) fn row_rm(&mut self, call: &mut Call) -> Answer {
        let block = self.table_id(call)?;
        let rows = self.given_rows(call, &block)?;
        if rows.is_empty() {
            return Err(usage("row rm takes at least one row."));
        }
        let remove = match only(rows) {
            Ok(row) => Mutation::RemoveRow { block, row },
            Err(rows) => Mutation::RemoveRows { block, rows },
        };
        Ok(answer(&self.write_as(call, remove)?))
    }
}
