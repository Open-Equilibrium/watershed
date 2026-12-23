use std::collections::HashSet;

use liquid_channel::{Failure, ROWS_DEFAULT, ROWS_MAX};
use serde_json::{Value, json};

use crate::agent::Gate;
use crate::cli::{Answer, Call, answer, missing, pick, sorting, usage};
use crate::database::{self, Database, Field};
use crate::database_query::{Filter, GroupUnit, Match, RowQuery, Sort};
use crate::role::Scope;
use crate::row_json::row_fields;
use crate::row_page::id_of;
use crate::store::Store;
use crate::{
    BlockId, Cell, Created, Document, FieldId, FieldKind, Mutation, PageId, Place, Row, RowId,
    TableEntry, Workspace,
};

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
            let option = field
                .options
                .iter()
                .find(|option| option.name == text)
                .ok_or_else(wrong)?;
            Cell::Select(option.id.clone())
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
            format!(
                "The agent's Role does not allow read on {}, so rows cannot be sorted or filtered by it.",
                field.name
            ),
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
    if hidden.is_none() && field.kind == FieldKind::Id {
        return Err(unsettable(field));
    }
    Ok((field, cell_of(field, value)?))
}

fn set_cells(database: &Database, call: &Call) -> Result<Vec<(FieldId, Cell)>, Failure> {
    let pairs = call.strings("set")?.into_iter();
    pairs
        .map(|pair| assigned(database, None, pair).map(|(field, cell)| (field.id.clone(), cell)))
        .collect()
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
                if !field.prefix.is_empty() {
                    value["prefix"] = json!(field.prefix);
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
        let joined = self.joined_views(&table)?;
        for (page, _) in self.table_views(&table)?.into_iter().chain(joined) {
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
                if !view.tables().contains(&table) {
                    continue;
                }
                let tabs: Vec<Value> = view
                    .tabs
                    .iter()
                    .map(|tab| json!({"name": tab.setup.name, "layout": tab.setup.layout.key()}))
                    .collect();
                let mut listed = json!({
                    "id": view.id.to_string(),
                    "page": page.to_string(),
                    "title": view.title,
                    "tabs": tabs,
                });
                if view.joined.is_some() {
                    let plan = self.joined_plan(call.permission, &page, &view.id)?;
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
            let (field, cell) = assigned(&database, Some(&hidden), pair)?;
            filters.push(Filter {
                field: field.id.clone(),
                matches: Match::Is(cell),
            });
        }
        let mut sorts = Vec::new();
        for spec in call.strings("sort")? {
            let (name, descending) = sorting(spec)?;
            sorts.push(Sort {
                field: readable_field(&database, &hidden, name)?.id.clone(),
                descending,
            });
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
        let cells = set_cells(&database, call)?;
        let filled = !cells.is_empty();
        let add = Mutation::AddRow {
            block,
            place: Place::Last,
            cells,
        };
        if filled && self.gate(call.permission, &add)? == Gate::Propose {
            return Err(Failure::new(
                "refused",
                "This thread's Role only proposes rows, so a row cannot be added with values here.",
            ));
        }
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
        let cells = set_cells(&database, call)?;
        if cells.is_empty() {
            return Ok(Value::Null);
        }
        let set = Mutation::SetCells { block, row, cells };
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
