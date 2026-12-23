use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use automerge::ROOT;
use automerge::transaction::Transactable;

use crate::database::Database;
use crate::database_query::{self, Gone};
use crate::grouping::{Groups, SubGrouping, SubGroups};
use crate::model::{self, ICON, NAME, PAGE, VIEWS};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Area, AreaId, BlockId, Cell, Code, Conversation, Document, Error, Field,
    FieldId, FieldKind, LinkedRow, Media, PageEntry, PageId, RowId, TableEntry, Used, View, ViewId,
    calculation, chart, conversation, database, drawing, total,
};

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
        let mut tables = self.every_table()?;
        tables.retain(|table| table.template.is_none());
        Ok(tables)
    }

    pub fn every_table(&mut self) -> Result<Vec<TableEntry>, Error> {
        Ok(model::tables(self.doc(&Document::Workspace)?))
    }

    pub fn database(&mut self, table: &BlockId) -> Result<Option<database::Database>, Error> {
        let Some(name) = self.table_name(table)? else {
            return Ok(None);
        };
        let Some(read) = self.table_setup(table)? else {
            return Ok(None);
        };
        let read = self.with_former(table, read)?;
        Ok(Some(database::Database {
            name,
            fields: read.fields.clone(),
        }))
    }

    pub(crate) fn with_former(
        &mut self,
        table: &BlockId,
        mut read: Arc<database::Database>,
    ) -> Result<Arc<database::Database>, Error> {
        if read.fields.iter().any(|field| field.kind == FieldKind::Id) {
            let own = self.own_prefixes(table)?;
            let ids = Arc::make_mut(&mut read).fields.iter_mut();
            for field in ids.filter(|field| field.kind == FieldKind::Id) {
                field.former.clone_from(&own);
                field.former.retain(|prefix| *prefix != field.prefix);
            }
        }
        Ok(read)
    }

    pub(crate) fn table_setup(
        &mut self,
        table: &BlockId,
    ) -> Result<Option<Arc<database::Database>>, Error> {
        let document = Document::Table(table.clone());
        self.doc(&document)?;
        let loaded = self.docs.get_mut(&document).expect("loaded above");
        if loaded.doc.pending_ops() > 0 {
            return Ok(database::read(&loaded.doc, table)?.map(Arc::new));
        }
        let heads = loaded.doc.get_heads();
        if let Some((at, held)) = &loaded.fields
            && *at == heads
        {
            return Ok(Some(held.clone()));
        }
        let Some(read) = database::read(&loaded.doc, table)? else {
            return Ok(None);
        };
        let setup = match loaded.fields.take() {
            Some((_, held)) if *held == read => held,
            _ => Arc::new(read),
        };
        loaded.fields = Some((heads, setup.clone()));
        Ok(Some(setup))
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
        let query = database_query::RowQuery {
            sorts: Vec::new(),
            filters: Vec::new(),
            unit: database_query::GroupUnit::default(),
            within: Vec::new(),
            start: 0,
            limit: usize::MAX,
            search: None,
            totals: Vec::new(),
        };
        let rows = self.rows(table, &query)?.rows;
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
        if let Some(database) = self.database(table)? {
            query = database_query::usable(&database, query);
            query
                .filters
                .retain(|filter| database.field(&filter.field).is_ok());
            query
                .sorts
                .retain(|sort| database.field(&sort.field).is_ok());
        }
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
        let query = &database_query::checked(&database, query)?;
        if database_query::by_formula(&database, query) {
            return self.formula_page(table, &database, query);
        }
        let gone = self.gone_links(table, &database, query.asked())?;
        let (_, index) = self.table_index(table)?;
        let mut rows = database_query::rows(index, &database, query, &gone)?;
        rows.uses = self.fill_rows(table, &mut rows.rows)?;
        if !query.totals.is_empty() {
            let all = self.all_rows(table, &database, query, true)?;
            rows.totals = crate::total::compute(&all.rows, &database.fields, &query.totals);
            rows.uses = all.uses;
        }
        Ok(rows)
    }

    pub fn row_ids(
        &mut self,
        table: &BlockId,
        query: &database_query::RowQuery,
    ) -> Result<Vec<RowId>, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let query = &database_query::checked(&database, query)?;
        if database_query::by_formula(&database, query) {
            let (rows, _) = self.formula_rows(table, &database, query)?;
            let rows = rows.into_iter().skip(query.start).take(query.limit);
            return Ok(rows.map(|row| row.id).collect());
        }
        let gone = self.gone_links(table, &database, query.asked())?;
        let (_, index) = self.table_index(table)?;
        let rows = database_query::matching(&database, query, &gone, index.rows.iter());
        let rows = rows.into_iter().skip(query.start).take(query.limit);
        Ok(rows.map(|row| row.id.clone()).collect())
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
    ) -> Result<Groups, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let query = &database_query::checked(&database, query)?;
        let grouped = [database.field(field)?];
        self.read_linked(table, &grouped)?;
        let (mut groups, uses) =
            if database_query::computes(&database, query, &grouped) || !query.totals.is_empty() {
                let (rows, uses) = self.whole_rows(table, &database, query, &grouped)?;
                let places = self.places(grouped[0], query.unit)?;
                let groups = database_query::groups(&database, query, field, places, rows);
                (groups, uses)
            } else {
                let gone = self.gone_links(table, &database, query.asked())?;
                let index = self.held_index(table).ok_or(Error::NotFound)?;
                let rows = database_query::matching(&database, query, &gone, index.rows.iter());
                let places = self.places(grouped[0], query.unit)?;
                let mut groups = database_query::groups(&database, query, field, places, rows);
                let mut uses = BTreeSet::new();
                for group in &mut groups {
                    uses.extend(self.fill_rows(table, &mut group.rows)?);
                }
                (groups, uses.into_iter().collect())
            };
        self.name_groups(&grouped, groups.iter_mut())?;
        Ok(Groups { groups, uses })
    }

    pub fn sub_groups(
        &mut self,
        table: &BlockId,
        query: &database_query::RowQuery,
        field: &FieldId,
        sub: &SubGrouping,
    ) -> Result<SubGroups, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let query = &database_query::checked(&database, query)?;
        let grouped = [database.field(field)?, database.field(&sub.field)?];
        self.read_linked(table, &grouped)?;
        let asked = (field, sub);
        let whole = if database_query::computes(&database, query, &grouped) {
            Some(self.whole_rows(table, &database, query, &grouped)?)
        } else {
            None
        };
        let gone = self.gone_links(table, &database, query.asked())?;
        let places = (
            self.places(grouped[0], query.unit)?,
            self.places(grouped[1], query.unit)?,
        );
        let mut found = match whole {
            Some((rows, uses)) => {
                let (found, rows) =
                    database_query::sub_groups(&database, query.limit, asked, places, &rows);
                found.filled(rows, uses)
            }
            None => {
                let index = self.held_index(table).ok_or(Error::NotFound)?;
                let rows = database_query::matching(&database, query, &gone, index.rows.iter());
                let (found, mut rows) =
                    database_query::sub_groups(&database, query.limit, asked, places, &rows);
                let uses = self.fill_rows(table, &mut rows)?;
                found.filled(rows, uses)
            }
        };
        self.name_groups(&grouped, found.named())?;
        Ok(found)
    }

    fn whole_rows(
        &mut self,
        table: &BlockId,
        database: &Database,
        query: &database_query::RowQuery,
        grouped: &[&Field],
    ) -> Result<(Vec<database::Row>, Vec<Used>), Error> {
        if database_query::computes(database, query, grouped) {
            return self.formula_rows(table, database, query);
        }
        let all = self.all_rows(table, database, query, query.limit > 0)?;
        Ok((all.rows, all.uses))
    }

    fn table_fields(&mut self, table: &BlockId) -> Result<Vec<Field>, Error> {
        Ok(self
            .database(table)?
            .map_or_else(Vec::new, |database| database.fields))
    }

    pub(crate) fn fill_rows(
        &mut self,
        table: &BlockId,
        rows: &mut [database::Row],
    ) -> Result<Vec<Used>, Error> {
        let uses = calculation::fill(self, table, rows)?;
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
        let links = database.fields.iter();
        let links: Vec<&Field> = links.filter(|f| f.kind == FieldKind::Link).collect();
        let mut wanted: HashMap<&BlockId, HashSet<&RowId>> = HashMap::new();
        for (field, target) in links.iter().filter_map(|f| Some((f, f.link.as_ref()?))) {
            for row in rows.iter() {
                if let Some(Cell::Links(linked)) = row.cell(&field.id) {
                    wanted.entry(target).or_default().extend(linked);
                }
            }
        }
        let mut names = HashMap::new();
        for (target, linked) in wanted {
            let linked: Vec<RowId> = linked.into_iter().cloned().collect();
            names.insert(target, self.row_names(target, Some(&linked))?);
        }
        for field in &links {
            let known = field.link.as_ref().and_then(|target| names.get(target));
            for row in rows.iter_mut() {
                let Some(Cell::Links(linked)) = row.cell(&field.id).cloned() else {
                    continue;
                };
                let shown: Vec<LinkedRow> = linked
                    .iter()
                    .filter_map(|id| known?.get(id).cloned())
                    .collect();
                row.cells
                    .retain(|(id, _)| *id != field.id || !shown.is_empty());
                if let Some((_, cell)) = row.cells.iter_mut().find(|(id, _)| *id == field.id) {
                    *cell = Cell::Links(shown.iter().map(|linked| linked.id.clone()).collect());
                }
                row.links.push((field.id.clone(), shown));
            }
        }
        Ok(())
    }

    pub(crate) fn row_names(
        &mut self,
        table: &BlockId,
        only: Option<&[RowId]>,
    ) -> Result<HashMap<RowId, LinkedRow>, Error> {
        let Some(database) = self.database(table)? else {
            return Ok(HashMap::new());
        };
        let title = database.title();
        let mut fields = database.fields.iter();
        let numbered = fields.find(|field| field.kind == FieldKind::Id);
        let shown = |row: &database::Row, field: Option<&Field>| {
            field.and_then(|field| Some(row.cell(&field.id)?.text(field)))
        };
        let live: Vec<&FieldId> = title.iter().chain(&numbered).map(|f| &f.id).collect();
        let (_, index) = self.database_index(table)?;
        let rows = database_query::search_rows(index, &live, only).into_iter();
        let named = rows.map(|row| {
            let linked = LinkedRow {
                table: table.clone(),
                name: shown(&row, title).unwrap_or_default(),
                shown_id: shown(&row, numbered),
                page: row.page,
                id: row.id.clone(),
            };
            (row.id, linked)
        });
        Ok(named.collect())
    }

    fn formula_rows(
        &mut self,
        table: &BlockId,
        database: &Database,
        query: &database_query::RowQuery,
    ) -> Result<(Vec<database::Row>, Vec<Used>), Error> {
        let all = self.all_rows(table, database, query, false)?;
        let gone = Gone::default();
        Ok((
            database_query::matching(database, query, &gone, all.rows.into_iter()),
            all.uses,
        ))
    }

    fn formula_page(
        &mut self,
        table: &BlockId,
        database: &Database,
        query: &database_query::RowQuery,
    ) -> Result<database_query::Rows, Error> {
        let (rows, uses) = self.formula_rows(table, database, query)?;
        let totals = if query.totals.is_empty() {
            Vec::new()
        } else {
            total::compute(&rows, &database.fields, &query.totals)
        };
        Ok(database_query::Rows {
            count: rows.len(),
            rows: rows
                .into_iter()
                .skip(query.start)
                .take(query.limit)
                .collect(),
            totals,
            uses,
        })
    }

    pub(crate) fn all_rows(
        &mut self,
        table: &BlockId,
        database: &Database,
        query: &database_query::RowQuery,
        sorted: bool,
    ) -> Result<database_query::Rows, Error> {
        let mut all = database_query::RowQuery {
            start: 0,
            limit: usize::MAX,
            totals: Vec::new(),
            ..query.clone()
        };
        if !sorted {
            all.sorts.clear();
        }
        let gone = self.gone_links(table, database, all.asked())?;
        let (_, index) = self.database_index(table)?;
        let mut rows = database_query::rows(index, database, &all, &gone)?;
        rows.uses = self.fill_rows(table, &mut rows.rows)?;
        Ok(rows)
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
