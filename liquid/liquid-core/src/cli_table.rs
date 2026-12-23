use std::collections::HashSet;
use std::fmt::Display;

use liquid_channel::{Failure, MAX_CHANGE_BYTES, MAX_ROWS_PER_CHANGE, ROWS_DEFAULT, ROWS_MAX};
use serde_json::{Map, Value, json};

use crate::agent::Gate;
use crate::cli::{Answer, Call, answer, missing, pick, usage};
use crate::database::{self, Database, Field, valid_date};
use crate::database_query::{Filter, GroupUnit, Match, RowQuery, Sort};
use crate::mutation::Cells;
use crate::role::Scope;
use crate::row_json::{field_json, value_json};
use crate::row_page::id_of;
use crate::store::Store;
use crate::{
    BlockId, Cell, Created, Document, FieldId, FieldKind, FieldTotal, Mutation, PageId, Place, Row,
    RowId, TableEntry, Total, Workspace,
};

const ONE_WAY: &str = "Give the values with --set or with --file, not both.";

fn wrong_value(field: &Field, value: impl Display) -> Failure {
    Failure::new(
        "bad_value",
        format!("{value} is no value for {}.", field.name),
    )
}

fn settable(kind: FieldKind) -> bool {
    matches!(
        kind,
        FieldKind::Text
            | FieldKind::Date
            | FieldKind::Number
            | FieldKind::Checkbox
            | FieldKind::Select
    )
}

fn cell_of(field: &Field, text: &str) -> Result<Cell, Failure> {
    let wrong = || wrong_value(field, text);
    Ok(match field.kind {
        FieldKind::Text => Cell::Text(text.to_owned()),
        FieldKind::Date if valid_date(text) => Cell::Date(text.to_owned()),
        FieldKind::Date => return Err(wrong()),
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
            let option = field
                .options
                .iter()
                .find(|option| option.name == text)
                .ok_or_else(wrong)?;
            Cell::Select(option.id.clone())
        }
        _ => {
            return Err(Failure::new(
                "unsupported",
                format!("The field {} cannot be set from the CLI.", field.name),
            ));
        }
    })
}

fn shown_json(field: &Field, row: &Row) -> Value {
    let linked = row.links.iter().find(|(known, _)| *known == field.id);
    match linked {
        Some((_, linked)) => linked
            .iter()
            .map(|(id, name)| json!({"id": id.to_string(), "name": name}))
            .collect(),
        None => field_json(field, row),
    }
}

fn row_json(table: &BlockId, fields: &[&Field], row: &Row) -> Value {
    let cells: Map<String, Value> = fields
        .iter()
        .map(|field| (field.name.clone(), shown_json(field, row)))
        .filter(|(_, value)| !value.is_null() && value.as_array().is_none_or(|all| !all.is_empty()))
        .collect();
    let mut listed = json!({"id": row.id.to_string(), "cells": cells});
    if row.page {
        listed["page"] = json!(id_of(table, &row.id).to_string());
    }
    listed
}

fn total_named(name: &str) -> Option<Total> {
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

fn field_named<'a>(database: &'a Database, name: &str) -> Result<&'a Field, Failure> {
    database
        .fields
        .iter()
        .find(|field| field.id.as_str() == name || field.name == name)
        .ok_or_else(|| Failure::new("not_found", format!("No field named {name}.")))
}

fn readable_field<'a>(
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

fn assigned<'a>(
    database: &'a Database,
    hidden: Option<&[FieldId]>,
    pair: &str,
) -> Result<(&'a Field, Cell), Failure> {
    let (name, value) = pair
        .split_once('=')
        .ok_or_else(|| usage(format!("{pair} is not =-separated")))?;
    let field = match hidden {
        Some(hidden) => readable_field(database, hidden, name)?,
        None => field_named(database, name)?,
    };
    Ok((field, cell_of(field, value)?))
}

fn set_cells(database: &Database, call: &Call) -> Result<Cells, Failure> {
    let pairs = call.strings("set")?.into_iter();
    pairs
        .map(|pair| assigned(database, None, pair).map(|(field, cell)| (field.id.clone(), cell)))
        .collect()
}

fn cell_from(field: &Field, value: &Value) -> Result<Cell, Failure> {
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Number(_) | Value::Bool(_) => value.to_string(),
        Value::Null if settable(field.kind) => return Ok(Cell::Empty),
        _ if settable(field.kind) => return Err(wrong_value(field, value)),
        _ => String::new(),
    };
    cell_of(field, &text)
}

struct Line {
    row: Option<RowId>,
    cells: Cells,
}

fn line_from(database: &Database, line: &str) -> Result<Line, Failure> {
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
        Some(Value::String(id)) => Some(RowId::parse(id).ok_or_else(|| no_row(id))?),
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
        cells.push((field.id.clone(), cell_from(field, value)?));
    }
    Ok(Line { row, cells })
}

fn lines_of<T>(
    database: &Database,
    text: &str,
    mut taken: impl FnMut(Line) -> Result<T, Failure>,
) -> Result<Vec<T>, Failure> {
    let given: Vec<(usize, &str)> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .collect();
    if given.is_empty() {
        return Err(usage("The file holds no row."));
    }
    few_enough(given.len())?;
    given
        .into_iter()
        .map(|(at, line)| {
            line_from(database, line)
                .and_then(&mut taken)
                .map_err(|mut failure| {
                    failure.error = format!("Line {}: {}", at + 1, failure.error);
                    failure
                })
        })
        .collect()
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

fn no_row(id: &str) -> Failure {
    Failure::new("not_found", format!("No row with the id {id}."))
}

fn is_known(known: &HashSet<RowId>, row: &RowId) -> Result<(), Failure> {
    match known.contains(row) {
        true => Ok(()),
        false => Err(no_row(row.as_str())),
    }
}

fn row_ids(call: &Call) -> Result<Vec<RowId>, Failure> {
    let mut rows = Vec::new();
    for id in call.strings("rows")? {
        let row = RowId::parse(id).ok_or_else(|| no_row(id))?;
        if !rows.contains(&row) {
            rows.push(row);
        }
    }
    few_enough(rows.len())?;
    Ok(rows)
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
        let tables = self.readable_tables(call)?.into_iter();
        let found = tables.map(|table| (table.id, table.name)).collect();
        pick(given, "Table", found)
    }

    fn table_named(&mut self, call: &Call) -> Result<(BlockId, Database), Failure> {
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
                if !field.formula.is_empty() {
                    value["formula"] = json!(field.formula);
                }
                value
            })
            .collect();
        let mut views = Vec::new();
        let mut pages: Vec<PageId> = self
            .readable_pages(call)?
            .into_iter()
            .map(|(_, page)| page.id)
            .collect();
        let mut known: HashSet<PageId> = pages.iter().cloned().collect();
        for (page, _) in self.table_views(&table)? {
            if known.insert(page.clone())
                && self.live_row_page(&page)?.is_some()
                && self.may_read(call, &Scope::Page(page.clone()))?
            {
                pages.push(page);
            }
        }
        for page in pages {
            let shown = Document::Page(page.clone());
            for view in self.visiting(shown, |w| w.views(&page, 0, usize::MAX))? {
                if view.block != table {
                    continue;
                }
                let tabs: Vec<Value> = view
                    .tabs
                    .iter()
                    .map(|tab| json!({"name": tab.setup.name, "layout": tab.setup.layout.key()}))
                    .collect();
                views.push(json!({
                    "id": view.id.to_string(),
                    "page": page.to_string(),
                    "title": view.title,
                    "tabs": tabs,
                }));
            }
        }
        Ok(json!({
            "id": table.to_string(),
            "name": database.name,
            "fields": fields,
            "views": views,
        }))
    }

    pub(crate) fn rows_listed(&mut self, call: &Call) -> Answer {
        let (table, database) = self.table_named(call)?;
        let holds = format!("A page holds at most {ROWS_MAX} rows.");
        let window = call.window("table rows", holds, ROWS_MAX, ROWS_DEFAULT)?;
        let hidden = self.hidden_fields(call.permission, &table, &database, &[])?;
        let mut filters = Vec::new();
        for pair in call.strings("where")? {
            let (field, cell) = assigned(&database, Some(&hidden), pair)?;
            filters.push(Filter {
                field: field.id.clone(),
                matches: Match::Is(cell),
            });
        }
        let mut sorts = Vec::new();
        for spec in call.strings("sort")? {
            let (name, order) = spec.split_once(':').unwrap_or((spec, ""));
            sorts.push(Sort {
                field: readable_field(&database, &hidden, name)?.id.clone(),
                descending: order == "desc",
            });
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
            unit: GroupUnit::default(),
            within: None,
            start: window.start,
            limit: window.limit,
            search: call.text("search")?.map(str::to_owned),
            totals,
        };
        let page = self.rows(&table, &query)?;
        let rows = page.rows.iter().map(|row| row_json(&table, &fields, row));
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
        let withheld: Vec<&str> = withheld.map(|field| field.name.as_str()).collect();
        if !withheld.is_empty() {
            listed["hidden"] = json!(withheld);
        }
        Ok(listed)
    }

    pub(crate) fn row_add(&mut self, call: &mut Call) -> Answer {
        let (block, database) = self.table_named(call)?;
        let set = set_cells(&database, call)?;
        let rows = match call.text("text")? {
            Some(_) if !set.is_empty() => return Err(usage(ONE_WAY)),
            Some(text) => lines_of(&database, text, |line| match line.row {
                Some(_) => Err(usage("row add makes the ids of its rows itself.")),
                None => Ok(line.cells),
            })?,
            None => vec![set],
        };
        small_enough(rows.iter().map(|cells| (1, cells)))?;
        let filled = rows.iter().any(|cells| !cells.is_empty());
        let add = match only(rows) {
            Ok(cells) => Mutation::AddRow {
                block,
                place: Place::Last,
                cells,
            },
            Err(rows) => Mutation::AddRows { block, rows },
        };
        if filled && self.gate(call.permission, &add)? == Gate::Propose {
            return Err(Failure::new(
                "refused",
                "This thread's Role only proposes rows, so a row cannot be added with values here.",
            ));
        }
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
        let given = row_ids(call)?;
        let set = set_cells(&database, call)?;
        let known = self.known_rows(&block)?;
        let mut sets: Vec<(Vec<RowId>, Cells)> = match call.text("text")? {
            Some(_) if !given.is_empty() || !set.is_empty() => return Err(usage(ONE_WAY)),
            Some(text) => {
                let mut named = HashSet::new();
                lines_of(&database, text, |line| {
                    let row = line
                        .row
                        .ok_or_else(|| usage("Each line of row set takes the id of its row."))?;
                    is_known(&known, &row)?;
                    if !named.insert(row.clone()) {
                        return Err(usage(format!("The row {row} has a line already.")));
                    }
                    Ok((vec![row], line.cells))
                })?
            }
            None if given.is_empty() => return Err(usage("row set takes at least one row.")),
            None => {
                given.iter().try_for_each(|row| is_known(&known, row))?;
                vec![(given, set)]
            }
        };
        small_enough(sets.iter().map(|(rows, cells)| (rows.len(), cells)))?;
        if sets.iter().all(|(_, cells)| cells.is_empty()) {
            return Ok(Value::Null);
        }
        let set = match sets.as_mut_slice() {
            [(rows, cells)] if rows.len() == 1 => Mutation::SetCells {
                block,
                row: rows.remove(0),
                cells: std::mem::take(cells),
            },
            _ => Mutation::SetRows { block, sets },
        };
        Ok(answer(&self.write_as(call, set)?))
    }

    pub(crate) fn row_rm(&mut self, call: &mut Call) -> Answer {
        let block = self.table_id(call)?;
        let rows = row_ids(call)?;
        if rows.is_empty() {
            return Err(usage("row rm takes at least one row."));
        }
        let known = self.known_rows(&block)?;
        rows.iter().try_for_each(|row| is_known(&known, row))?;
        let remove = match only(rows) {
            Ok(row) => Mutation::RemoveRow { block, row },
            Err(rows) => Mutation::RemoveRows { block, rows },
        };
        Ok(answer(&self.write_as(call, remove)?))
    }

    fn known_rows(&mut self, table: &BlockId) -> Result<HashSet<RowId>, Failure> {
        let (_, index) = self.table_index(table)?;
        Ok(index.row_ids().into_iter().collect())
    }
}
