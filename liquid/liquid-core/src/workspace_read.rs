use std::collections::HashMap;

use automerge::ROOT;

use crate::database::Database;
use crate::database_query;
use crate::model::{self, ICON, NAME, PAGE, VIEWS};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Area, AreaId, BlockId, Cell, Code, Conversation, Document, Error, Field,
    FieldId, FieldKind, Media, PageEntry, PageId, RowId, TableEntry, Used, View, ViewId,
    calculation, chart, conversation, database, drawing, total,
};

#[cfg(test)]
thread_local! {
    pub(crate) static SCHEMAS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn fill_groups(
    groups: &mut [database_query::Group],
    fill: impl FnOnce(&mut Vec<database::Row>) -> Result<(), Error>,
) -> Result<(), Error> {
    let counts: Vec<usize> = groups.iter().map(|group| group.rows.len()).collect();
    let mut rows: Vec<database::Row> = groups
        .iter_mut()
        .flat_map(|group| std::mem::take(&mut group.rows))
        .collect();
    if rows.is_empty() {
        return Ok(());
    }
    fill(&mut rows)?;
    let mut rows = rows.into_iter();
    for (group, count) in groups.iter_mut().zip(counts) {
        group.rows = rows.by_ref().take(count).collect();
    }
    Ok(())
}

impl<S: Store> Workspace<S> {
    pub fn areas(&mut self) -> Result<Vec<Area>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let fixed = crate::capability::fixed_areas(doc);
        Ok(model::areas(doc)
            .into_iter()
            .filter(|area| !fixed.contains(&area.id))
            .collect())
    }

    pub(crate) fn all_areas(&mut self) -> Result<Vec<Area>, Error> {
        Ok(model::areas(self.doc(&Document::Workspace)?))
    }

    pub fn pages(&mut self, area: &AreaId) -> Result<Vec<PageEntry>, Error> {
        Ok(model::pages(self.doc(&Document::Area(area.clone()))?))
    }

    pub fn page_entry(&mut self, area: &AreaId, page: &PageId) -> Result<Option<PageEntry>, Error> {
        Ok(model::page(
            self.doc(&Document::Area(area.clone()))?,
            page.as_str(),
        ))
    }

    pub fn views(&mut self, page: &PageId, start: usize, limit: usize) -> Result<Vec<View>, Error> {
        Ok(self.page(page)?.1.window(start, limit))
    }

    pub fn arranged(&mut self, page: &PageId) -> Result<bool, Error> {
        Ok(self.page(page)?.1.arranged())
    }

    pub fn view_count(&mut self, page: &PageId) -> Result<usize, Error> {
        Ok(self.page(page)?.1.len())
    }

    pub fn section(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Option<Vec<crate::Paragraph>>, Error> {
        Ok(model::section(self.page_doc(page)?, block.as_str()))
    }

    pub fn code(&mut self, page: &PageId, block: &BlockId) -> Result<Option<Code>, Error> {
        Ok(model::code(self.page_doc(page)?, block.as_str()))
    }

    pub fn math(&mut self, page: &PageId, block: &BlockId) -> Result<Option<String>, Error> {
        Ok(model::math(self.page_doc(page)?, block.as_str()))
    }

    pub fn media(&mut self, page: &PageId, block: &BlockId) -> Result<Option<Media>, Error> {
        Ok(model::media(self.page_doc(page)?, block.as_str()))
    }

    pub fn drawing(
        &mut self,
        page: &PageId,
        block: &BlockId,
        pages: std::ops::Range<u32>,
    ) -> Result<Option<drawing::Drawing>, Error> {
        drawing::read(self.page_doc(page)?, block, pages)
    }

    pub fn calculation(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Option<calculation::Calculation>, Error> {
        calculation::read(self, page, block)
    }

    pub fn chart(&mut self, page: &PageId, block: &BlockId) -> Result<Option<chart::Chart>, Error> {
        let Some(mut chart) = chart::read(self, page, block)? else {
            return Ok(None);
        };
        chart.used_by = chart::users(self, page, block)?;
        Ok(Some(chart))
    }

    pub fn conversation(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Option<Conversation>, Error> {
        Ok(conversation::read(self.page_doc(page)?, block))
    }

    pub fn name_and_icon(&mut self) -> Result<(String, String), Error> {
        let doc = self.doc(&Document::Workspace)?;
        Ok((
            model::string(doc, &ROOT, NAME).unwrap_or_default(),
            model::string(doc, &ROOT, ICON).unwrap_or_default(),
        ))
    }

    pub fn tables(&mut self) -> Result<Vec<TableEntry>, Error> {
        Ok(model::tables(self.doc(&Document::Workspace)?))
    }

    pub fn database(&mut self, table: &BlockId) -> Result<Option<database::Database>, Error> {
        let Some(name) = self.table_name(table)? else {
            return Ok(None);
        };
        #[cfg(test)]
        SCHEMAS.set(SCHEMAS.get() + 1);
        let read = database::read(self.doc(&Document::Table(table.clone()))?, table)?;
        Ok(read.map(|database| database::Database { name, ..database }))
    }

    pub fn formula_last_values(
        &mut self,
        table: &BlockId,
    ) -> Result<Vec<(FieldId, crate::Value)>, Error> {
        let Some(database) = self.database(table)? else {
            return Ok(Vec::new());
        };
        let formulas: Vec<FieldId> = database
            .fields
            .iter()
            .filter(|field| field.kind == FieldKind::Formula)
            .map(|field| field.id.clone())
            .collect();
        if formulas.is_empty() {
            return Ok(Vec::new());
        }
        let (rows, _) = self.columns(table, &formulas)?;
        Ok(formulas
            .into_iter()
            .filter_map(|field| {
                let shown = rows.iter().rev().find_map(|row| {
                    row.computed
                        .iter()
                        .find(|(id, _)| *id == field)
                        .map(|(_, value)| value)
                        .filter(|value| match value {
                            crate::Value::Number(_) | crate::Value::Bool(_) => true,
                            crate::Value::Text(text) => !text.is_empty(),
                            crate::Value::Blank | crate::Value::Error(_) => false,
                        })
                })?;
                Some((field, shown.clone()))
            })
            .collect())
    }

    pub fn on_page(
        &mut self,
        page: Option<&PageId>,
        table: &BlockId,
        mut query: database_query::RowQuery,
    ) -> Result<database_query::RowQuery, Error> {
        let Some(page) = page else {
            return Ok(query);
        };
        let mut waiting = query
            .filters
            .iter_mut()
            .filter(|filter| filter.matches == database_query::Match::ThisRow)
            .peekable();
        if waiting.peek().is_none() {
            return Ok(query);
        }
        let Some((shown, row)) = self.row_of(page)? else {
            return Ok(query);
        };
        let fields = self
            .database(table)?
            .map_or_else(Vec::new, |read| read.fields);
        for filter in waiting {
            if fields
                .iter()
                .any(|field| field.id == filter.field && field.link.as_ref() == Some(&shown))
            {
                filter.matches = database_query::Match::Is(crate::Cell::Links(vec![row.clone()]));
            }
        }
        Ok(query)
    }

    pub fn rows(
        &mut self,
        table: &BlockId,
        query: &database_query::RowQuery,
    ) -> Result<database_query::Rows, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        if database_query::by_formula(&database, query) {
            return self.formula_page(table, &database, query);
        }
        let (doc, index) = self.table_index(table)?;
        let mut rows = database_query::rows(doc, index, table, query)?;
        if total::fields(&query.totals)
            .iter()
            .any(|field| database_query::is_formula(&database, field))
        {
            let (all, _) = self.formula_rows(table, &database, query, None)?;
            rows.totals = total::compute(&all, &database.fields, &query.totals);
        } else if !query.totals.is_empty() {
            rows.totals = database_query::totals(doc, index, table, &database, query);
        }
        rows.uses = self.fill_rows(table, &mut rows.rows)?;
        Ok(rows)
    }

    pub fn one_row(&mut self, table: &BlockId, row: &RowId) -> Result<database_query::Rows, Error> {
        let fields = self.table_fields(table)?;
        let live: Vec<&FieldId> = fields.iter().map(|field| &field.id).collect();
        let (_, index) = self.table_index(table)?;
        let mut rows = database_query::search_rows(index, &live, Some(std::slice::from_ref(row)));
        let uses = self.fill_rows(table, &mut rows)?;
        Ok(database_query::Rows {
            count: rows.len(),
            rows,
            totals: Vec::new(),
            uses,
        })
    }

    pub fn groups(
        &mut self,
        table: &BlockId,
        query: &database_query::RowQuery,
        field: &FieldId,
    ) -> Result<Vec<database_query::Group>, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let by_formula = database_query::by_formula(&database, query)
            || database_query::is_formula(&database, field);
        if by_formula
            || total::fields(&query.totals)
                .iter()
                .any(|field| database_query::is_formula(&database, field))
        {
            let mut query = query.clone();
            if !by_formula && query.limit == 0 {
                query.sorts.clear();
            }
            let (rows, _) = self.formula_rows(table, &database, &query, Some(field))?;
            let mut groups = database_query::groups(&database, &query, field, rows)?;
            fill_groups(&mut groups, |rows| {
                if query.limit == usize::MAX {
                    self.link_names(table, rows)?;
                } else {
                    *rows = self.whole_rows(table, &database, rows)?.0;
                }
                Ok(())
            })?;
            return Ok(groups);
        }
        let (doc, index) = self.table_index(table)?;
        let mut groups =
            database_query::indexed_groups(doc, index, table, &database, query, field)?;
        fill_groups(&mut groups, |rows| {
            self.fill_rows(table, rows)?;
            Ok(())
        })?;
        Ok(groups)
    }

    fn table_fields(&mut self, table: &BlockId) -> Result<Vec<Field>, Error> {
        Ok(self
            .database(table)?
            .map_or_else(Vec::new, |database| database.fields))
    }

    fn fill_rows(
        &mut self,
        table: &BlockId,
        rows: &mut [database::Row],
    ) -> Result<Vec<Used>, Error> {
        let uses = calculation::fill(self, table, rows, None)?;
        self.link_names(table, rows)?;
        Ok(uses)
    }

    pub(crate) fn link_names(
        &mut self,
        table: &BlockId,
        rows: &mut [database::Row],
    ) -> Result<(), Error> {
        let Some(database) = self.database(table)? else {
            return Ok(());
        };
        for field in database
            .fields
            .iter()
            .filter(|field| field.kind == FieldKind::Link)
        {
            let Some(target) = &field.link else {
                continue;
            };
            let linked: Vec<RowId> = rows
                .iter()
                .filter_map(|row| match row.cell(&field.id) {
                    Some(Cell::Links(linked)) => Some(linked),
                    _ => None,
                })
                .flatten()
                .cloned()
                .collect();
            let known = self.row_names(target, &linked)?;
            for row in rows.iter_mut() {
                let Some(Cell::Links(linked)) = row.cell(&field.id).cloned() else {
                    continue;
                };
                let mut shown = Vec::new();
                for id in linked {
                    let Some((name, page)) = known.get(&id) else {
                        continue;
                    };
                    if *page && !row.linked.contains(&id) {
                        row.linked.push(id.clone());
                    }
                    shown.push((id, name.clone()));
                }
                row.links.push((field.id.clone(), shown));
            }
        }
        Ok(())
    }

    fn row_names(
        &mut self,
        table: &BlockId,
        rows: &[RowId],
    ) -> Result<HashMap<RowId, (String, bool)>, Error> {
        if rows.is_empty() {
            return Ok(HashMap::new());
        }
        let Some(first) = self
            .database(table)?
            .and_then(|database| database.fields.into_iter().next())
        else {
            return Ok(HashMap::new());
        };
        let (_, index) = self.database_index(table)?;
        Ok(database_query::search_rows(index, &[&first.id], Some(rows))
            .into_iter()
            .map(|row| {
                let name = row
                    .cell(&first.id)
                    .map(|cell| cell.text(&first))
                    .unwrap_or_default();
                (row.id, (name, row.page))
            })
            .collect())
    }

    pub(crate) fn columns(
        &mut self,
        table: &BlockId,
        fields: &[FieldId],
    ) -> Result<(Vec<database::Row>, Vec<Used>), Error> {
        let (_, index) = self.table_index(table)?;
        let fields_read: Vec<&FieldId> = fields.iter().collect();
        let mut rows = database_query::search_rows(index, &fields_read, None);
        let uses = calculation::fill(self, table, &mut rows, Some(fields))?;
        Ok((rows, uses))
    }

    fn formula_rows(
        &mut self,
        table: &BlockId,
        database: &Database,
        query: &database_query::RowQuery,
        grouped: Option<&FieldId>,
    ) -> Result<(Vec<database::Row>, Vec<Used>), Error> {
        let mut read = total::fields(&query.totals);
        read.extend(database_query::compared(query).chain(grouped).cloned());
        let read: Vec<FieldId> = database
            .fields
            .iter()
            .map(|field| &field.id)
            .filter(|field| query.limit == usize::MAX || read.contains(field))
            .cloned()
            .collect();
        let all = database_query::RowQuery {
            sorts: Vec::new(),
            ..query.clone()
        };
        let (doc, index) = self.database_index(table)?;
        let mut rows = database_query::columns(doc, index, table, database, &all, &read);
        let uses = calculation::fill(self, table, &mut rows, Some(&read))?;
        Ok((
            database_query::matching(database, query, rows.into_iter()),
            uses,
        ))
    }

    fn formula_page(
        &mut self,
        table: &BlockId,
        database: &Database,
        query: &database_query::RowQuery,
    ) -> Result<database_query::Rows, Error> {
        let (mut rows, mut uses) = self.formula_rows(table, database, query, None)?;
        let (count, totals) = (
            rows.len(),
            total::compute(&rows, &database.fields, &query.totals),
        );
        if query.limit == usize::MAX {
            rows.drain(..count.min(query.start));
            self.link_names(table, &mut rows)?;
            return Ok(database_query::Rows {
                count,
                rows,
                totals,
                uses,
            });
        }
        let window = count.min(query.start)..count.min(query.start.saturating_add(query.limit));
        let (shown, of_shown) = self.whole_rows(table, database, &rows[window])?;
        uses.extend(
            of_shown
                .into_iter()
                .filter(|used| !uses.contains(used))
                .collect::<Vec<_>>(),
        );
        Ok(database_query::Rows {
            count,
            rows: shown,
            totals,
            uses,
        })
    }

    fn whole_rows(
        &mut self,
        table: &BlockId,
        database: &Database,
        rows: &[database::Row],
    ) -> Result<(Vec<database::Row>, Vec<Used>), Error> {
        let ids: Vec<RowId> = rows.iter().map(|row| row.id.clone()).collect();
        let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
        let (_, index) = self.database_index(table)?;
        let mut whole = database_query::search_rows(index, &live, Some(&ids));
        let uses = self.fill_rows(table, &mut whole)?;
        let places: HashMap<&RowId, usize> =
            ids.iter().enumerate().map(|(at, id)| (id, at)).collect();
        whole.sort_by_key(|row| places.get(&row.id).copied());
        Ok((whole, uses))
    }

    pub fn table_views(&mut self, table: &BlockId) -> Result<Vec<(PageId, ViewId)>, Error> {
        if self.table_name(table)?.is_none() {
            return Err(Error::NotFound);
        }
        let doc = self.doc(&Document::Table(table.clone()))?;
        Ok(model::sorted(doc, VIEWS)
            .into_iter()
            .filter_map(|entry| Some((PageId::stored(entry.get(PAGE)?), ViewId::stored(&entry.id))))
            .collect())
    }

    pub fn view(&mut self, page: &PageId, view: &ViewId) -> Result<Option<View>, Error> {
        Ok(self.page(page)?.1.view(view).cloned())
    }

    pub fn history(
        &mut self,
        before: Option<&ActionId>,
        limit: usize,
    ) -> Result<Vec<Action>, Error> {
        self.store.history(before, limit)
    }
}
