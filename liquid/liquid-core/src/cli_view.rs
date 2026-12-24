use liquid_channel::{Failure, ROWS_DEFAULT, ROWS_MAX};
use serde_json::{Map, Value, json};

use crate::cli::{Answer, Call, missing, pick, sorting, usage};
use crate::cli_table::{Asked, any_of, cell_of, fitting, sorted_by};
use crate::database_query::{Filter, Match, RowQuery, usable};
use crate::joined::table_column;
use crate::joined_query::{Plan, Source};
use crate::role::Scope;
use crate::row_json::{cell_json, empty_json, value_json};
use crate::row_page::id_of;
use crate::store::Store;
use crate::{
    BlockKind, Document, Error, FieldId, JoinedColumn, JoinedRow, PageId, TabSetup, ViewId,
    Workspace,
};

pub(crate) fn column_named<'a>(plan: &'a Plan, name: &str) -> Result<&'a JoinedColumn, Failure> {
    let columns = &plan.shown.columns;
    let known = columns.iter().map(|column| &column.field);
    let known = known.map(|field| (&field.id, field.name.as_str()));
    let id = pick(name, "column", known.collect())?;
    let found = columns.iter().find(|column| column.field.id == *id);
    let found = found.ok_or_else(|| missing("column"))?;
    if !plan.members.is_empty()
        && !found.members.is_empty()
        && plan
            .members
            .iter()
            .filter(|member| member.native(&found.field.id).is_some())
            .all(|member| member.withholds(&found.field.id))
    {
        return Err(Failure::new(
            "denied",
            format!(
                "The agent's Role does not allow read on {}, so rows cannot be sorted or filtered by it.",
                found.field.name
            ),
        ));
    }
    Ok(found)
}

pub(crate) fn wanted(plan: &Plan, pair: &str) -> Result<Filter, Failure> {
    let columns = plan.shown.columns.iter();
    let asked = Asked::of(pair, columns.map(|column| &column.field))?;
    let value = asked.value;
    let field = &column_named(plan, asked.name)?.field;
    let cell = cell_of(&any_of(field), value).map_err(|failure| {
        if field.options.is_empty() {
            return failure;
        }
        let known: Vec<&str> = field
            .options
            .iter()
            .map(|option| option.name.as_str())
            .collect();
        Failure::new(
            "bad_value",
            format!(
                "{value} is no value for {}. It has {}.",
                field.name,
                known.join(", ")
            ),
        )
    })?;
    let filter = fitting(&plan.database, field, Match::of(cell), value)?;
    asked.turned(&plan.database, filter)
}

fn row_listed(plan: &Plan, member: &Source, group: Option<&FieldId>, row: &JoinedRow) -> Value {
    let mut cells = Map::new();
    let mut hidden = Vec::new();
    for column in &plan.shown.columns {
        let Some(native) = member.native(&column.field.id) else {
            continue;
        };
        let name = column.field.name.clone();
        if row.hidden.contains(native) {
            hidden.push(name.clone());
            cells.insert(name, Value::Null);
            continue;
        }
        let shown = match (row.row.computed(native), member.database.field(native)) {
            (Some(value), _) => value_json(value),
            (None, Ok(field)) => row
                .row
                .cell(native)
                .map_or_else(|| empty_json(field), |cell| cell_json(field, cell)),
            (None, Err(_)) => Value::Null,
        };
        cells.insert(name, shown);
    }
    let mut listed = json!({
        "table": member.id.to_string(),
        "tableName": plan
            .shown
            .tables
            .iter()
            .find(|table| table.id == member.id)
            .map_or("", |table| table.name.as_str()),
        "id": row.row.id.to_string(),
        "cells": cells,
    });
    if let Some(group) = group.filter(|group| !member.withholds(group))
        && let Ok(field) = plan.database.field(group)
    {
        listed["group"] = member
            .cell(group, &row.row)
            .map_or(Value::Null, |cell| cell_json(field, &cell));
    }
    if row.row.page {
        listed["page"] = json!(id_of(&member.id, &row.row.id).to_string());
    }
    if !hidden.is_empty() {
        listed["hidden"] = json!(hidden);
    }
    listed
}

impl<S: Store> Workspace<S> {
    pub(crate) fn view_named(&mut self, call: &Call) -> Result<(PageId, ViewId), Failure> {
        let given = call.required("view")?;
        let view = ViewId::parse(given).ok_or_else(|| missing("View"))?;
        for (_, page) in self.readable_pages(call, |_| true)? {
            if self.shows_view(&page.id, &view)? {
                return Ok((page.id, view));
            }
        }
        for table in self.readable_tables(call)? {
            let rows = Document::Table(table.id.clone());
            for page in self.visiting(rows, |w| w.written_row_pages(&table.id))? {
                if self.may_read(call, &Scope::Page(page.clone()))?
                    && self.shows_view(&page, &view)?
                {
                    return Ok((page, view));
                }
            }
        }
        Err(missing("View"))
    }

    fn shows_view(&mut self, page: &PageId, view: &ViewId) -> Result<bool, Error> {
        let shown = Document::Page(page.clone());
        let found = self.visiting(shown, |w| w.view(page, view))?;
        Ok(found.is_some_and(|found| found.kind == BlockKind::Database))
    }

    fn tab_setup(
        &mut self,
        call: &Call,
        page: &PageId,
        view: &ViewId,
    ) -> Result<Option<TabSetup>, Failure> {
        let Some(given) = call.text("tab") else {
            return Ok(None);
        };
        let shown = self.view(page, view)?.ok_or_else(|| missing("View"))?;
        let named = shown
            .tabs
            .iter()
            .map(|tab| (tab.id.clone(), tab.setup.name.clone()))
            .collect();
        let tab = pick(given, "tab", named)?;
        Ok(shown
            .tabs
            .into_iter()
            .find(|known| known.id == tab)
            .map(|known| known.setup))
    }

    pub(crate) fn view_rows(&mut self, call: &Call) -> Answer {
        let holds = format!("A page holds at most {ROWS_MAX} rows.");
        let limit = call.limit("view rows", holds, ROWS_MAX, ROWS_DEFAULT)?;
        if limit == 0 {
            return Err(usage("view rows --limit takes at least 1 row."));
        }
        let start = call.text("cursor").map_or(Ok(0), |cursor| {
            cursor
                .parse::<usize>()
                .map_err(|_| usage("The cursor is not one from view rows."))
        })?;
        let (page, view) = self.view_named(call)?;
        let plan = self.joined_plan(call.permission, &page, &view)?;
        let setup = self.tab_setup(call, &page, &view)?;
        let group = setup.as_ref().and_then(|setup| setup.group.clone());
        let (sorts, filters) =
            setup.map_or_else(Default::default, |setup| (setup.sorts, setup.filters));
        let shown = RowQuery {
            sorts,
            filters,
            unit: crate::GroupUnit::default(),
            within: None,
            start,
            limit,
            search: None,
            totals: Vec::new(),
        };
        let mut query = usable(&plan.database, shown);
        for pair in call.strings("where")? {
            query.filters.push(wanted(&plan, pair)?);
        }
        let given = call.strings("sort")?;
        if !given.is_empty() {
            query.sorts.clear();
        }
        for spec in given {
            let (name, descending) = sorting(spec)?;
            let field = &column_named(&plan, name)?.field;
            query
                .sorts
                .push(sorted_by(&plan.database, field, descending)?);
        }
        let read = self.planned_rows(&plan, &page, &query)?;
        let next = start + read.rows.len();
        let group = group.filter(|group| *group != table_column());
        let rows = read.rows.iter().filter_map(|row| {
            let member = plan.members.iter().find(|member| member.id == row.table)?;
            Some(row_listed(&plan, member, group.as_ref(), row))
        });
        Ok(json!({
            "rows": rows.collect::<Vec<_>>(),
            "count": read.count,
            "cursor": (next < read.count).then(|| next.to_string()),
            "incomplete": read.incomplete,
        }))
    }
}
