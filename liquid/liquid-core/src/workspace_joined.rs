use std::collections::HashMap;
use std::sync::Arc;

use crate::agent::unreadable;
use crate::database;
use crate::database_query::{self, Gone, GroupUnit, QueryRow};
use crate::grouping::{self, Group, Groups, Places, SubGrouping, SubGroups};
use crate::joined::{self, Member};
use crate::joined_query::{self, HELD, Held, Moved, Plan, Sources};
use crate::role::Scope;
use crate::store::Store;
use crate::{
    BlockId, BlockKind, Cell, Error, FieldId, FieldTotal, JoinedRow, JoinedRows, JoinedTables,
    PageId, Permission, Row, RowId, RowQuery, Total, Used, Value, View, ViewId, Workspace,
};

type Pick = (usize, usize);
type Totalled = Vec<(FieldId, Value)>;

impl<S: Store> Workspace<S> {
    pub fn joined_tables(
        &mut self,
        reader: &Permission,
        page: &PageId,
        view: &ViewId,
    ) -> Result<JoinedTables, Error> {
        Ok(self.joined_plan(reader, page, view)?.shown.clone())
    }

    pub fn joined_choice(
        &mut self,
        reader: &Permission,
        page: &PageId,
        view: &ViewId,
        tables: &[BlockId],
    ) -> Result<JoinedTables, Error> {
        let shown = self.readable_view(reader, page, view)?;
        let stored = self.choosing(&shown, tables)?;
        let (members, incomplete) = self.members(reader, tables)?;
        Ok(match members.as_slice() {
            [table] if !incomplete => joined::single(table),
            _ => joined::resolve(&stored, &members, incomplete),
        })
    }

    pub fn joined_rows(
        &mut self,
        reader: &Permission,
        page: &PageId,
        view: &ViewId,
        query: &RowQuery,
    ) -> Result<JoinedRows, Error> {
        let plan = self.joined_plan(reader, page, view)?;
        let query = database_query::usable(&plan.database, query.clone(), self.today());
        self.planned_rows(&plan, page, &query)
    }

    pub fn joined_row_ids(
        &mut self,
        reader: &Permission,
        page: &PageId,
        view: &ViewId,
        query: &RowQuery,
    ) -> Result<Vec<(BlockId, RowId)>, Error> {
        let plan = self.joined_plan(reader, page, view)?;
        let query = database_query::usable(&plan.database, query.clone(), self.today());
        let at = self.held_answer(&plan, page, &query, &[])?;
        let picks = self.joined[at].picks().skip(query.start).take(query.limit);
        let picks: Vec<Pick> = picks.collect();
        let mut found = Vec::with_capacity(picks.len());
        for (table, row) in picks {
            let table = &plan.members[table].id;
            let index = self.held_index(table).ok_or(Error::NotFound)?;
            found.push((table.clone(), index.rows[row].id.clone()));
        }
        Ok(found)
    }

    pub(crate) fn planned_rows(
        &mut self,
        plan: &Arc<Plan>,
        page: &PageId,
        query: &RowQuery,
    ) -> Result<JoinedRows, Error> {
        let at = self.held_answer(plan, page, query, &[])?;
        let held = &self.joined[at];
        let every: Vec<Pick> = if query.totals.is_empty() {
            Vec::new()
        } else {
            held.picks().collect()
        };
        let count = held.merged.len();
        let read = held.uses.clone();
        let window: Vec<Pick> = held.picks().skip(query.start).take(query.limit).collect();
        let (rows, mut uses) = self.picked(plan, &window)?;
        let (mut totals, summed) = self.joined_totals(plan, &query.totals, &[every])?;
        uses.extend(read.into_iter().chain(summed));
        uses.sort();
        uses.dedup();
        self.was_about_first(plan);
        Ok(JoinedRows {
            count,
            rows,
            totals: totals.pop().unwrap_or_default(),
            partial: partial(plan, &query.totals),
            incomplete: plan.shown.incomplete || plan.leaves_out(query),
            uses,
        })
    }

    pub fn joined_groups(
        &mut self,
        reader: &Permission,
        page: &PageId,
        view: &ViewId,
        query: &RowQuery,
        field: &FieldId,
    ) -> Result<Groups<JoinedRow>, Error> {
        let plan = self.joined_plan(reader, page, view)?;
        self.planned_groups(&plan, page, query, field)
    }

    pub(crate) fn planned_groups(
        &mut self,
        plan: &Arc<Plan>,
        page: &PageId,
        query: &RowQuery,
        field: &FieldId,
    ) -> Result<Groups<JoinedRow>, Error> {
        let query = &database_query::usable(&plan.database, query.clone(), self.today());
        let at = self.held_answer(plan, page, query, &[field])?;
        let held = &self.joined[at];
        let places = self.joined_places(plan, field, query.unit, query.empty_groups)?;
        let cells = held.grouped().map(|([cell], pick)| (cell, pick));
        let buckets = grouping::groups(places, query, cells);
        let read = held.uses.clone();
        let every: Vec<Vec<Pick>> = if query.totals.is_empty() {
            vec![Vec::new(); buckets.len()]
        } else {
            buckets.iter().map(|bucket| bucket.rows.clone()).collect()
        };
        let (totals, summed) = self.joined_totals(plan, &query.totals, &every)?;
        let skipped = if query.totals.is_empty() {
            0
        } else {
            query.start
        };
        let mut windows = Vec::new();
        let mut sizes = Vec::new();
        for bucket in &buckets {
            let before = windows.len();
            windows.extend(bucket.rows.iter().skip(skipped).take(query.limit));
            sizes.push(windows.len() - before);
        }
        let (rows, mut uses) = self.picked(plan, &windows)?;
        uses.extend(read.into_iter().chain(summed));
        uses.extend(linked(plan, &[field]));
        uses.sort();
        uses.dedup();
        let mut rows = rows.into_iter();
        let groups = buckets
            .into_iter()
            .zip(totals)
            .zip(sizes)
            .map(|((bucket, totals), size)| Group {
                totals,
                ..bucket.filled(rows.by_ref().take(size).collect())
            });
        let mut groups: Vec<_> = groups.collect();
        self.name_joined(plan, &[field], groups.iter_mut())?;
        self.was_about_first(plan);
        Ok(Groups { groups, uses })
    }

    pub fn joined_sub_groups(
        &mut self,
        reader: &Permission,
        page: &PageId,
        view: &ViewId,
        query: &RowQuery,
        (field, sub): (&FieldId, &SubGrouping),
    ) -> Result<SubGroups<JoinedRow>, Error> {
        let plan = self.joined_plan(reader, page, view)?;
        let query = &database_query::usable(&plan.database, query.clone(), self.today());
        let at = self.held_answer(&plan, page, query, &[field, &sub.field])?;
        let held = &self.joined[at];
        let places = (
            self.joined_places(&plan, field, query.unit, query.empty_groups)?,
            self.joined_places(&plan, &sub.field, query.unit, Some(false))?,
        );
        let found = grouping::sub_groups(places, query.limit, sub, held.grouped());
        let read = held.uses.clone();
        let (rows, mut uses) = self.picked(&plan, &found.picks())?;
        uses.extend(read.into_iter().chain(linked(&plan, &[field, &sub.field])));
        uses.sort();
        uses.dedup();
        let mut found = found.filled(rows, uses);
        self.name_joined(&plan, &[field, &sub.field], found.named())?;
        self.was_about_first(&plan);
        Ok(found)
    }

    fn was_about_first(&mut self, plan: &Plan) {
        if let Some(first) = plan.members.first() {
            self.was_about(&first.id);
        }
    }

    fn joined_places(
        &self,
        plan: &Plan,
        column: &FieldId,
        unit: GroupUnit,
        empty: Option<bool>,
    ) -> Result<Places<'_>, Error> {
        let linking = self.positions(plan.linking(column));
        let stride = self.stride(unit);
        Places::new(plan.database.field(column)?, stride, linking, empty)
    }

    fn name_joined<'a>(
        &mut self,
        plan: &Plan,
        columns: &[&FieldId],
        groups: impl Iterator<Item = &'a mut Group<JoinedRow>>,
    ) -> Result<(), Error> {
        let linking = columns.iter().flat_map(|column| plan.linking(column));
        let mut targets: Vec<_> = linking
            .filter_map(|(_, field)| field.link.as_ref())
            .collect();
        targets.sort_unstable();
        targets.dedup();
        self.name_linked(&plan.from.reader, &targets, groups)
    }

    pub(crate) fn joined_plan(
        &mut self,
        reader: &Permission,
        page: &PageId,
        view: &ViewId,
    ) -> Result<Arc<Plan>, Error> {
        let shown = self.readable_view(reader, page, view)?;
        let (members, incomplete) = self.members(reader, shown.tables())?;
        let from = Sources {
            reader: reader.clone(),
            title: shown.title,
            stored: shown.joined,
            members,
            incomplete,
        };
        let mut plans = self.joined.iter().map(|held| &held.plan);
        Ok(match plans.find(|plan| plan.from == from) {
            Some(plan) => plan.clone(),
            None => Arc::new(Plan::new(from)),
        })
    }

    fn readable_view(
        &mut self,
        reader: &Permission,
        page: &PageId,
        view: &ViewId,
    ) -> Result<View, Error> {
        if !self
            .permission_allows(reader, &Scope::Page(page.clone()))?
            .read
        {
            return Err(unreadable());
        }
        let shown = self.view(page, view)?.ok_or(Error::NotFound)?;
        if shown.kind != BlockKind::Database {
            return Err(Error::WrongKind);
        }
        Ok(shown)
    }

    fn members(
        &mut self,
        reader: &Permission,
        tables: &[BlockId],
    ) -> Result<(Vec<Member>, bool), Error> {
        let mut incomplete = false;
        let mut members = Vec::new();
        for table in tables {
            let Some(name) = self.table_name(table)? else {
                continue;
            };
            if !self
                .permission_allows(reader, &Scope::Table(table.clone()))?
                .read
            {
                incomplete = true;
                continue;
            }
            let Some(database) = self.table_setup(table)? else {
                continue;
            };
            let database = self.with_former(table, database)?;
            let hidden = self.hidden_fields(reader, table, &database, &[])?;
            members.push(Member {
                id: table.clone(),
                name,
                database,
                hidden,
            });
        }
        Ok((members, incomplete))
    }

    fn held_answer(
        &mut self,
        plan: &Arc<Plan>,
        page: &PageId,
        query: &RowQuery,
        groups: &[&FieldId],
    ) -> Result<usize, Error> {
        for column in groups {
            for (table, field) in plan.linking(column) {
                self.read_target(&plan.from.reader, table, field)?;
            }
        }
        let this_row = if database_query::on_this_row(query) {
            self.every_place(page)?
        } else {
            Vec::new()
        };
        let stored = plan.from.stored.as_ref();
        let asked = plan.asked(query, groups, this_row);
        let sorted = asked.sorted();
        let mut stamps = Vec::new();
        for member in &plan.members {
            stamps.push(if member.needs_values(&asked) {
                None
            } else {
                let filters = member.own_filters(&asked);
                let links = database_query::asked_links(&member.database, &filters);
                let gone = self.gone_links(&plan.from.reader, &member.id, links)?;
                Some((self.table_index(&member.id)?.1.stamp, gone))
            });
        }
        let known = self
            .joined
            .iter()
            .position(|held| {
                held.asked == asked && (Arc::ptr_eq(&held.plan, plan) || held.plan.alike(plan))
            })
            .map(|at| self.joined.remove(at));
        if let Some(held) = known.as_ref()
            && held.stamps == stamps
            && stamps.iter().all(Option::is_some)
            && (sorted || same_order(held.plan.from.stored.as_ref(), stored))
        {
            self.joined.extend(known.map(|held| Held {
                plan: plan.clone(),
                ..held
            }));
            return Ok(self.joined.len() - 1);
        }
        let mut lists = Vec::new();
        let mut uses = Vec::new();
        for (at, member) in plan.members.iter().enumerate() {
            let kept = known
                .as_ref()
                .filter(|held| stamps[at].is_some() && held.stamps[at] == stamps[at])
                .map(|held| held.lists[at].clone());
            lists.push(match (kept, &stamps[at]) {
                (Some(list), _) => list,
                (None, None) => {
                    let (rows, read) = self.valued_rows(&plan.from.reader, &member.id)?;
                    uses.extend(read);
                    let gone = Gone::default();
                    Arc::new(member.matched(plan, &asked, &gone, rows.into_iter()))
                }
                (None, Some((_, gone))) => {
                    let (_, index) = self.table_index(&member.id)?;
                    Arc::new(member.matched(plan, &asked, gone, index.rows.iter()))
                }
            });
        }
        let mut merged = joined_query::merged(&lists, sorted);
        if !sorted && let Some(stored) = stored.filter(|stored| !stored.ranks.is_empty()) {
            merged = self.in_view_order(plan, stored, &lists, merged)?;
        }
        if self.joined.len() >= HELD {
            self.joined.remove(0);
        }
        self.joined.push(Held {
            plan: plan.clone(),
            asked,
            stamps,
            lists,
            merged,
            uses,
        });
        Ok(self.joined.len() - 1)
    }

    fn in_view_order(
        &mut self,
        plan: &Plan,
        stored: &joined::Joined,
        lists: &[Arc<joined_query::Matched>],
        merged: Vec<Pick>,
    ) -> Result<Vec<Pick>, Error> {
        for member in &plan.members {
            self.table_index(&member.id)?;
        }
        let indexes: Vec<&database::Index> = plan
            .members
            .iter()
            .filter_map(|member| self.held_index(&member.id))
            .collect();
        let mut moved = Vec::new();
        for (key, rank) in &stored.ranks {
            let Some((table, row)) = key.split_once('/') else {
                continue;
            };
            let row = RowId::stored(row);
            if let Some(at) = plan
                .members
                .iter()
                .position(|member| member.id.as_str() == table)
                && let Some(&row) = indexes[at].positions.get(&row)
            {
                moved.push(Moved {
                    table: at,
                    row,
                    rank,
                });
            }
        }
        let places: Vec<usize> = plan
            .members
            .iter()
            .filter_map(|member| stored.tables.iter().position(|table| *table == member.id))
            .collect();
        Ok(joined_query::ranked(
            merged,
            lists,
            &indexes,
            &places,
            &stored.tables,
            &moved,
        ))
    }

    pub fn conversion(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        kind: crate::FieldKind,
        several: bool,
    ) -> Result<database::Conversion, Error> {
        let known = self.database(table)?.ok_or(Error::NotFound)?;
        let (rows, _) = self.valued_rows(&Permission::Owner, table)?;
        database::conversion(
            self.table_doc(table)?,
            table,
            known.field(field)?,
            &rows,
            (kind, several),
        )
    }

    fn valued_rows(
        &mut self,
        reader: &Permission,
        table: &BlockId,
    ) -> Result<(Vec<Row>, Vec<Used>), Error> {
        let plain = RowQuery {
            sorts: Vec::new(),
            filters: Vec::new(),
            unit: database_query::GroupUnit::default(),
            within: Vec::new(),
            start: 0,
            limit: usize::MAX,
            search: None,
            totals: Vec::new(),
            empty_groups: None,
        };
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let all = self.all_rows(reader, table, &database, &plain, false)?;
        Ok((all.rows, all.uses))
    }

    pub(crate) fn picked(
        &mut self,
        plan: &Plan,
        picks: &[Pick],
    ) -> Result<(Vec<JoinedRow>, Vec<Used>), Error> {
        let mut found: Vec<Option<JoinedRow>> = vec![None; picks.len()];
        let mut uses = Vec::new();
        for (table, member) in plan.members.iter().enumerate() {
            let slots: Vec<usize> = (0..picks.len())
                .filter(|&slot| picks[slot].0 == table)
                .collect();
            if slots.is_empty() {
                continue;
            }
            let live: Vec<&FieldId> = member
                .database
                .fields
                .iter()
                .map(|field| &field.id)
                .collect();
            let (_, index) = self.table_index(&member.id)?;
            let mut rows: Vec<Row> = slots
                .iter()
                .map(|&slot| database_query::shown(&live, &index.rows[picks[slot].1]))
                .collect();
            uses.extend(self.fill_rows(&plan.from.reader, &member.id, &mut rows)?);
            for (slot, row) in slots.into_iter().zip(rows) {
                found[slot] = Some(member.strip(row));
            }
        }
        Ok((found.into_iter().flatten().collect(), uses))
    }

    fn joined_totals(
        &mut self,
        plan: &Plan,
        totals: &[FieldTotal],
        groups: &[Vec<Pick>],
    ) -> Result<(Vec<Totalled>, Vec<Used>), Error> {
        let totals: Vec<FieldTotal> = totals
            .iter()
            .filter(|total| {
                plan.database.field(&total.field).is_ok()
                    && !matches!(total.total, Total::Formula(_))
            })
            .cloned()
            .collect();
        if totals.is_empty() {
            return Ok((vec![Vec::new(); groups.len()], Vec::new()));
        }
        let mut valued: HashMap<usize, Vec<Row>> = HashMap::new();
        let mut uses = Vec::new();
        for (at, member) in plan.members.iter().enumerate() {
            self.table_index(&member.id)?;
            if totals
                .iter()
                .any(|total| member.computes(&total.field) && !member.withholds(&total.field))
            {
                let (rows, read) = self.valued_rows(&plan.from.reader, &member.id)?;
                valued.insert(at, rows);
                uses.extend(read);
            }
        }
        let indexes: Vec<&database::Index> = plan
            .members
            .iter()
            .filter_map(|member| self.held_index(&member.id))
            .collect();
        let value = |(table, row): Pick, column: &FieldId| -> Option<Cell> {
            let member = &plan.members[table];
            if member.withholds(column) {
                return None;
            }
            fn cell(
                member: &joined_query::Source,
                column: &FieldId,
                row: &impl QueryRow,
            ) -> Option<Cell> {
                member.cell(column, row).map(std::borrow::Cow::into_owned)
            }
            match valued.get(&table) {
                Some(rows) => cell(member, column, &rows[row]),
                None => cell(member, column, &&indexes[table].rows[row]),
            }
        };
        let blank = |total: &FieldTotal| total.total.numeric() && plan.currencies(&total.field) > 1;
        let summed = groups
            .iter()
            .map(|group| {
                let rows: Vec<Row> = group
                    .iter()
                    .map(|&pick| Row {
                        id: RowId::stored(""),
                        cells: totals
                            .iter()
                            .filter_map(|total| {
                                Some((total.field.clone(), value(pick, &total.field)?))
                            })
                            .collect(),
                        computed: Vec::new(),
                        links: Vec::new(),
                        marks: Vec::new(),
                        outside: None,
                        page: false,
                        kept_page: None,
                        comments: 0,
                    })
                    .collect();
                crate::total::compute(&rows, &plan.database.fields, &totals)
                    .into_iter()
                    .zip(&totals)
                    .map(|((field, shown), total)| {
                        (field, if blank(total) { Value::Blank } else { shown })
                    })
                    .collect()
            })
            .collect();
        Ok((summed, uses))
    }

    pub(crate) fn held_index(&self, table: &BlockId) -> Option<&database::Index> {
        self.docs
            .get(&crate::Document::Table(table.clone()))?
            .databases
            .get(table)
    }
}

fn linked<'a>(plan: &'a Plan, columns: &'a [&FieldId]) -> impl Iterator<Item = Used> + 'a {
    let linking = columns.iter().flat_map(|column| plan.linking(column));
    linking.filter_map(|(_, field)| field.link.clone().map(Used::Table))
}

fn same_order(a: Option<&Arc<joined::Joined>>, b: Option<&Arc<joined::Joined>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || (a.ranks == b.ranks && a.tables == b.tables),
        (None, None) => true,
        _ => false,
    }
}

fn partial(plan: &Plan, totals: &[FieldTotal]) -> Vec<FieldId> {
    totals
        .iter()
        .map(|total| &total.field)
        .filter(|column| plan.members.iter().any(|member| member.withholds(column)))
        .cloned()
        .collect()
}
