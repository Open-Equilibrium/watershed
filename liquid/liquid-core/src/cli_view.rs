use liquid_channel::{Failure, ROWS_DEFAULT, ROWS_MAX};
use serde_json::{Map, Value, json};

use crate::cli::{Answer, Call, missing, pick, sorting};
use crate::cli_table::{Asked, any_of, cell_of, fitting, moving, sorted_by, tell_days};
use crate::database_query::{Filter, Match, RowQuery, usable};
use crate::joined::table_column;
use crate::joined_query::{Plan, Source};
use crate::role::Scope;
use crate::row_json::{cell_json, empty_json, value_json};
use crate::store::Store;
use crate::{
    BlockKind, Cell, Document, Error, FieldId, JoinedColumn, JoinedRow, Layout, MeantDays, PageId,
    RowId, Tab, TabSetup, View, ViewId, Workspace, moving_date, tab,
};

const GROUPS_MAX: usize = 100;

pub(crate) fn column_named<'a>(plan: &'a Plan, name: &str) -> Result<&'a JoinedColumn, Failure> {
    let columns = &plan.shown.columns;
    let known = columns.iter().map(|column| &column.field);
    let known = known.map(|field| (&field.id, field.name.as_str()));
    let id = pick(name, "column", known.collect())?;
    let found = columns.iter().find(|column| column.field.id == *id);
    let found = found.ok_or_else(|| missing("column"))?;
    let (closed, all) = plan.withholding(&found.field.id);
    if closed > 0 && closed == all {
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
    if let Some(filter) = asked.compared(&plan.database, field)? {
        return Ok(filter);
    }
    if let Some(moving) = moving(field, value) {
        let filter = fitting(&plan.database, field, Match::Moving(moving), value)?;
        return asked.turned(&plan.database, filter);
    }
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

fn row_listed(
    plan: &Plan,
    member: &Source,
    groups: [Option<&FieldId>; 2],
    row: &JoinedRow,
) -> Value {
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
    for (key, group) in ["group", "subGroup"].into_iter().zip(groups) {
        if let Some(group) = group.filter(|group| !member.withholds(group))
            && let Ok(field) = plan.database.field(group)
        {
            listed[key] = member
                .cell(group, &row.row)
                .map_or(Value::Null, |cell| cell_json(field, &cell));
        }
    }
    if row.row.page {
        listed["page"] = json!(row.row.page_in(&member.id).to_string());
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
        let Some(given) = call.text("tab")? else {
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

    pub(crate) fn boards_described(
        &mut self,
        call: &Call,
        page: &PageId,
        view: &View,
    ) -> Result<Vec<Value>, Failure> {
        let tabs = view.tabs.iter();
        let tabs: Vec<&Tab> = tabs
            .filter(|tab| tab.setup.layout == Layout::Board)
            .collect();
        let mut boards = Vec::new();
        if tabs.is_empty() {
            return Ok(boards);
        }
        let plan = self.joined_plan(call.permission, page, &view.id)?;
        let name = |field: &FieldId| {
            let field = plan.database.field(field).ok();
            field.map(|field| field.name.as_str())
        };
        for tab in tabs {
            let setup = tab::live(&plan.database, &tab.setup);
            let Some(field) = tab::board_group(&plan.database, &setup) else {
                continue;
            };
            let (closed, all) = plan.withholding(&field.id);
            if closed > 0 && closed == all {
                continue;
            }
            let query = RowQuery {
                sorts: Vec::new(),
                filters: setup.filters.clone(),
                unit: setup.group_unit,
                within: Vec::new(),
                start: 0,
                limit: 0,
                search: None,
                totals: Vec::new(),
                empty_groups: setup.shows_empty_groups(&field.id),
            };
            let found = self.planned_groups(&plan, page, &query, &field.id)?;
            let left = found.groups.len().saturating_sub(GROUPS_MAX);
            let held = |group: &crate::Group<JoinedRow>| {
                group.count > 0 || setup.limit(&field.id, &group.value).is_some()
            };
            let mut shown: Vec<usize> = (0..found.groups.len()).collect();
            shown.sort_by_key(|at| !held(&found.groups[*at]));
            shown.truncate(GROUPS_MAX);
            shown.sort_unstable();
            let groups = shown.iter().map(|at| {
                let group = &found.groups[*at];
                let mut listed = json!({
                    "value": match &group.value {
                        Cell::Links(rows) => json!(rows.first().map(RowId::as_str)),
                        value => cell_json(field, value),
                    },
                    "rows": group.count,
                });
                if let Some(limit) = setup.limit(&field.id, &group.value) {
                    listed["limit"] = json!(limit);
                }
                listed
            });
            let sub_group = setup.sub_group.as_ref().filter(|sub| **sub != field.id);
            let (hidden, _) = sub_group.map_or((0, 0), |sub_group| plan.withholding(sub_group));
            let mut board = json!({
                "name": view.title,
                "view": view.id.to_string(),
                "tab": tab.setup.name,
                "group": field.name,
                "subGroup": sub_group.filter(|_| hidden == 0).and_then(name),
                "groups": groups.collect::<Vec<_>>(),
                "groupsLeft": left,
                "incomplete": plan.shown.incomplete || closed > 0 || plan.leaves_out(&query),
            });
            tell_days(&mut board, &self.told_days(&plan, &query.filters));
            boards.push(board);
        }
        Ok(boards)
    }

    fn told_days(&self, plan: &Plan, filters: &[Filter]) -> Vec<MeantDays> {
        let open = |filter: &&Filter| plan.withholding(&filter.field).0 == 0;
        moving_date::meant(&plan.database, filters.iter().filter(open), self.today())
    }

    pub(crate) fn view_rows(&mut self, call: &Call) -> Answer {
        let holds = format!("A page holds at most {ROWS_MAX} rows.");
        let window = call.window("view rows", holds, ROWS_MAX, ROWS_DEFAULT)?;
        let (page, view) = self.view_named(call)?;
        let plan = self.joined_plan(call.permission, &page, &view)?;
        let setup = self.tab_setup(call, &page, &view)?;
        let groups = setup.as_ref().map(|setup| {
            let group = match setup.layout {
                Layout::Board => tab::board_group(&plan.database, setup),
                _ => None,
            };
            let group = group.map(|field| field.id.clone());
            [group.or(setup.group.clone()), setup.sub_group.clone()]
        });
        let groups = groups.unwrap_or_default();
        let (sorts, filters) =
            setup.map_or_else(Default::default, |setup| (setup.sorts, setup.filters));
        let shown = RowQuery {
            sorts,
            filters,
            unit: crate::GroupUnit::default(),
            within: Vec::new(),
            start: window.start,
            limit: window.limit,
            search: None,
            totals: Vec::new(),
            empty_groups: None,
        };
        let mut asked = shown.filters.clone();
        let today = self.today();
        let mut query = usable(&plan.database, shown, today);
        for pair in call.strings("where")? {
            let mut filter = wanted(&plan, pair)?;
            asked.push(filter.clone());
            moving_date::settle([&mut filter], today);
            query.filters.push(filter);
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
        let groups = groups.each_ref().map(|group| {
            let group = group.as_ref();
            group.filter(|group| **group != table_column())
        });
        let rows = read.rows.iter().filter_map(|row| {
            let member = plan.members.iter().find(|member| member.id == row.table)?;
            Some(row_listed(&plan, member, groups, row))
        });
        let mut listed = json!({
            "rows": rows.collect::<Vec<_>>(),
            "count": read.count,
            "incomplete": read.incomplete,
        });
        window.mark(&mut listed, window.end() < read.count);
        tell_days(&mut listed, &self.told_days(&plan, &asked));
        Ok(listed)
    }
}
