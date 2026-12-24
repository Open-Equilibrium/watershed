use std::collections::{HashMap, HashSet};

use liquid_channel::{Failure, ROWS_DEFAULT, ROWS_MAX};
use serde_json::{Value, json};

use crate::cli::{Answer, Call, answer, missing, pick, sorting, usage};
use crate::database::{self, Database, Field};
use crate::database_query::{Filter, GroupUnit, Match, RowQuery, Sort, check_filter, check_sort};
use crate::role::Scope;
use crate::row_json::row_fields;
use crate::row_page::id_of;
use crate::store::Store;
use crate::{
    BlockId, Cell, Created, Document, Error, FieldId, FieldKind, LinkedRow, Mutation, PageId,
    Place, Row, RowId, TabSetup, TableEntry, ValueChange, Workspace, values,
};

fn listed(text: &str) -> Option<Vec<String>> {
    text.starts_with('[')
        .then(|| serde_json::from_str(text).ok())
        .flatten()
}

pub(crate) fn cell_of(field: &Field, text: &str) -> Result<Cell, Failure> {
    let wrong = || {
        Failure::new(
            "bad_value",
            format!("{text} is no value for {}.", field.name),
        )
    };
    Ok(match field.kind {
        FieldKind::Text => Cell::Text(text.to_owned()),
        FieldKind::Date => Cell::Date(text.to_owned()),
        FieldKind::Number => Cell::Number(text.parse::<f64>().map_err(|_| wrong())?),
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
        FieldKind::Id => Cell::Number(field.typed_number(text).ok_or_else(wrong)? as f64),
        _ => return Err(unsettable(field)),
    })
}

fn unsettable(field: &Field) -> Failure {
    Failure::new(
        "unsupported",
        format!("The field {} cannot be set from the CLI.", field.name),
    )
}

fn row_json(table: &BlockId, database: &Database, row: &Row, hidden: &[FieldId]) -> Value {
    let (cells, withheld) = row_fields(database, row, hidden);
    let mut listed = json!({"id": row.id.to_string(), "cells": cells});
    if row.page {
        listed["page"] = json!(id_of(table, &row.id).to_string());
    }
    if !withheld.is_empty() {
        listed["hidden"] = json!(withheld);
    }
    listed
}

fn shape_json(database: &Database, setup: &TabSetup) -> Value {
    let named = |field: &FieldId| database.field(field).ok().map(|field| field.name.as_str());
    let sorts = setup.sorts.iter().filter_map(|sort| {
        let order = if sort.descending { "desc" } else { "asc" };
        named(&sort.field).map(|name| format!("{name}:{order}"))
    });
    json!({
        "name": setup.name,
        "layout": setup.layout.key(),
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
            format!(
                "The agent's Role does not allow read on {}, so rows cannot be sorted or filtered by it.",
                field.name
            ),
        ));
    }
    Ok(field)
}

fn split(pair: &str) -> Result<(&str, &str), Failure> {
    pair.split_once('=')
        .ok_or_else(|| usage(format!("{pair} is not =-separated")))
}

pub(crate) struct Asked<'a> {
    pub(crate) name: &'a str,
    pub(crate) value: &'a str,
    not: bool,
}

impl<'a> Asked<'a> {
    pub(crate) fn of<'f>(
        pair: &'a str,
        fields: impl Iterator<Item = &'f Field> + Clone,
    ) -> Result<Self, Failure> {
        let (name, value) = split(pair)?;
        let named = |name: &str| {
            let mut fields = fields.clone();
            fields.any(|field| field.id.as_str() == name || field.name == name)
        };
        let not = name.strip_suffix('!');
        let is_id = |name: &&str| fields.clone().any(|field| field.id.as_str() == *name);
        if let Some(name) = not.filter(is_id) {
            return Ok(Self {
                name,
                value,
                not: true,
            });
        }
        match (named(name), not) {
            (true, Some(other)) if named(other) => Err(Failure::new(
                "ambiguous",
                format!(
                    "{pair} can mean the field {name} or not the field {other}. Give the field's id."
                ),
            )),
            (false, Some(name)) => Ok(Self {
                name,
                value,
                not: true,
            }),
            _ => Ok(Self {
                name,
                value,
                not: false,
            }),
        }
    }

    pub(crate) fn turned(&self, database: &Database, filter: Filter) -> Result<Filter, Failure> {
        if !self.not {
            return Ok(filter);
        }
        let matches = match filter.matches {
            Match::Empty => Match::NotEmpty,
            Match::Is(cell @ Cell::Links(_)) | Match::AnyOf(cell) => Match::NoneOf(cell),
            Match::Is(cell) => Match::IsNot(cell),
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
        Err(Error::WrongKind) => Err(Failure::new(
            "bad_value",
            format!("{text} is no value for {}.", field.name),
        )),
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

impl<S: Store> Workspace<S> {
    fn row_id(&mut self, call: &Call, table: &BlockId) -> Result<RowId, Failure> {
        let given = call.required("row")?;
        if let Some(row) = RowId::parse(given) {
            return Ok(row);
        }
        let named = self.rows_named(table, given)?.into_iter();
        let found = named.map(|row| (row, given.to_owned())).collect();
        pick(given, "row", found)
    }

    fn given_cell(&mut self, call: &Call, field: &Field, text: &str) -> Result<Cell, Failure> {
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
        let mut titled: Option<HashMap<String, Option<RowId>>> = None;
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
            let row = match (known, &titled) {
                (Some(row), _) => Some(row),
                (None, Some(titled)) => titled.get(&asked).cloned().flatten(),
                (None, None) => {
                    let read = titled.insert(self.rows_by_title(call, target)?);
                    read.get(&asked).cloned().flatten()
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
        for (row, LinkedRow { name, .. }) in self.row_names(table, None)? {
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
            cells.push((field.id.clone(), self.given_cell(call, field, text)?));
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
        let tables = self.readable_tables(call)?.into_iter();
        let listed = tables.map(|table| {
            json!({
                "id": table.id.to_string(),
                "name": table.name,
                "area": table.area.to_string(),
            })
        });
        Ok(listed.collect())
    }

    pub(crate) fn table_id(&mut self, call: &Call) -> Result<BlockId, Failure> {
        let given = call.required("table")?;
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
        let fields: Vec<Value> = database
            .fields
            .iter()
            .map(|field| {
                let mut value = json!({
                    "id": field.id.to_string(),
                    "name": field.name,
                    "kind": database::kind_name(field.kind),
                });
                if !field.options.is_empty() {
                    value["options"] = json!(
                        field
                            .options
                            .iter()
                            .map(|option| option.name.clone())
                            .collect::<Vec<_>>()
                    );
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
            for view in self.visiting(shown, |w| w.views(&page, 0, usize::MAX))? {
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
            }
        }
        Ok(json!({
            "id": table.to_string(),
            "name": database.name,
            "fields": fields,
            "views": views,
        }))
    }

    pub(crate) fn table_filter(
        &mut self,
        call: &Call,
        (database, hidden): (&Database, &[FieldId]),
        pair: &str,
    ) -> Result<Filter, Failure> {
        let asked = Asked::of(pair, database.fields.iter())?;
        let field = any_of(readable_field(database, hidden, asked.name)?);
        let matches = Match::of(self.given_cell(call, &field, asked.value)?);
        asked.turned(database, fitting(database, &field, matches, asked.value)?)
    }

    pub(crate) fn rows_listed(&mut self, call: &Call) -> Answer {
        let (table, database) = self.table_named(call)?;
        let holds = format!("A page holds at most {ROWS_MAX} rows.");
        let limit = call.limit("table rows", holds, ROWS_MAX, ROWS_DEFAULT)?;
        if limit == 0 {
            return Err(usage("table rows --limit takes at least 1 row."));
        }
        let start = call.text("cursor").map_or(Ok(0), |cursor| {
            cursor
                .parse::<usize>()
                .map_err(|_| usage("The cursor is not one from table rows."))
        })?;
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
        let query = RowQuery {
            sorts,
            filters,
            unit: GroupUnit::default(),
            within: None,
            start,
            limit,
            search: None,
            totals: Vec::new(),
        };
        let page = self.rows(&table, &query)?;
        let next = start + page.rows.len();
        let rows = page
            .rows
            .iter()
            .map(|row| row_json(&table, &database, row, &hidden));
        Ok(json!({
            "rows": rows.collect::<Vec<_>>(),
            "count": page.count,
            "cursor": (next < page.count).then(|| next.to_string()),
        }))
    }

    pub(crate) fn row_add(&mut self, call: &mut Call) -> Answer {
        let (block, database) = self.table_named(call)?;
        let cells = self.given_cells(call, &database, "set")?;
        let add = Mutation::AddRow {
            block,
            place: Place::Last,
            cells,
        };
        let applied = self.write_as(call, add)?;
        let mut added = answer(&applied);
        if let Some(Created::Row(row)) = &applied.created {
            added["row"] = json!(row.to_string());
        }
        Ok(added)
    }

    pub(crate) fn row_set(&mut self, call: &mut Call) -> Answer {
        let (block, database) = self.table_named(call)?;
        let row = self.row_id(call, &block)?;
        let cells = self.given_cells(call, &database, "set")?;
        let mut values = Vec::new();
        for (field, add) in self.given_cells(call, &database, "add")? {
            let remove = Cell::Empty;
            values.push(ValueChange { field, add, remove });
        }
        for (field, remove) in self.given_cells(call, &database, "remove")? {
            let add = Cell::Empty;
            values.push(ValueChange { field, add, remove });
        }
        if cells.is_empty() && values.is_empty() {
            return Ok(Value::Null);
        }
        let set = if values.is_empty() {
            Mutation::SetCells { block, row, cells }
        } else {
            Mutation::ChangeValues {
                block,
                row,
                cells,
                values,
            }
        };
        Ok(answer(&self.write_as(call, set)?))
    }

    pub(crate) fn row_rm(&mut self, call: &mut Call) -> Answer {
        let block = self.table_id(call)?;
        let row = self.row_id(call, &block)?;
        Ok(answer(
            &self.write_as(call, Mutation::RemoveRow { block, row })?,
        ))
    }
}
