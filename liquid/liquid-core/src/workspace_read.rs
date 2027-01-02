use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use automerge::ROOT;
use automerge::transaction::Transactable;

use crate::database::Database;
use crate::database_query::{self, Gone, QueryRow};
use crate::distinct::Distinct;
use crate::grouping::{self, Groups, Split, SubGrouping, SubGroups};
use crate::model::{self, ICON, NAME, PAGE, VIEWS};
use crate::row_move;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Area, AreaId, BlockId, Cell, Code, Conversation, Document, Embed, Error,
    Field, FieldId, FieldKind, LinkedRow, Media, PageEntry, PageId, Permission, RowId, TableEntry,
    Used, View, ViewId, calculation, conversation, database, drawing, embed, total,
};

fn also(uses: Vec<Used>, more: impl IntoIterator<Item = Used>) -> Vec<Used> {
    let all: BTreeSet<Used> = uses.into_iter().chain(more).collect();
    all.into_iter().collect()
}

fn linked(grouped: &[&Field]) -> impl Iterator<Item = Used> {
    let targets = grouped.iter().filter_map(|field| field.link.clone());
    targets.map(Used::Table)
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

    pub fn view_run(
        &mut self,
        page: &PageId,
        first: &ViewId,
        last: &ViewId,
    ) -> Result<Option<Vec<View>>, Error> {
        Ok(self.page(page)?.1.run(first, last))
    }

    pub fn view_texts(&mut self, page: &PageId) -> Result<Vec<(View, String)>, Error> {
        use crate::BlockKind;
        let (doc, order) = self.page(page)?;
        let blocks: HashMap<_, _> = model::children(doc, model::BLOCKS).into_iter().collect();
        let mut found = Vec::with_capacity(order.len());
        for view in order.window(0, usize::MAX) {
            let block = view.block.as_str();
            let text = match view.kind {
                BlockKind::Section => {
                    let object = blocks
                        .get(block)
                        .and_then(|entry| model::child(doc, entry, model::TEXT));
                    match object {
                        Some(object) => crate::section::editor_text(doc, &object)?,
                        None => String::new(),
                    }
                }
                BlockKind::Code => model::code(doc, block)
                    .map(|code| code.text)
                    .unwrap_or_default(),
                BlockKind::Database | BlockKind::Calculation | BlockKind::Chart => {
                    view.title.clone()
                }
                _ => String::new(),
            };
            found.push((view, text));
        }
        Ok(found)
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

    pub fn conversation(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Option<Conversation>, Error> {
        Ok(conversation::read(self.page_doc(page)?, block))
    }

    pub fn embed(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Option<(Embed, bool)>, Error> {
        let person = self.owner().clone();
        Ok(embed::read(self.page_doc(page)?, block, &person))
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
        let read = self.table_header(table)?;
        if let Some(schema) = &read {
            self.show_edits(table, &schema.fields)?;
        }
        Ok(read)
    }

    pub fn table_header(&mut self, table: &BlockId) -> Result<Option<database::Database>, Error> {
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
            page_template: read.page_template.clone(),
        }))
    }

    pub fn opening_rows(
        &mut self,
        table: &BlockId,
        schema: &Database,
        limit: usize,
    ) -> Result<(usize, Vec<database::Row>), Error> {
        let fields: Vec<_> = schema
            .fields
            .iter()
            .filter(|f| f.kind.from_history())
            .collect();
        if fields.is_empty()
            || schema
                .fields
                .iter()
                .any(|f| matches!(f.kind, FieldKind::Link | FieldKind::Formula | FieldKind::Id))
        {
            return Ok((0, vec![]));
        }
        let (_, index) = self.table_index(table)?;
        let count = index.rows.len();
        if index.edits.is_some() || count <= limit {
            return Ok((0, vec![]));
        }
        let mut rows = index.shown(schema, &(0..limit).collect::<Vec<_>>());
        for row in &mut rows {
            row.cells
                .extend(fields.iter().map(|f| (f.id.clone(), Cell::Empty)));
        }
        Ok((count, rows))
    }

    pub(crate) fn tab_database(
        &mut self,
        table: &BlockId,
    ) -> Result<Arc<database::Database>, Error> {
        let read = self.table_setup(table)?.ok_or(Error::NotFound)?;
        self.show_edits(table, &read.fields)?;
        self.with_former(table, read)
    }

    pub(crate) fn with_former(
        &mut self,
        table: &BlockId,
        mut read: Arc<database::Database>,
    ) -> Result<Arc<database::Database>, Error> {
        if read.fields.iter().any(|field| field.kind == FieldKind::Id) {
            let own = self.own_prefixes(table)?;
            let carried = self.carried_prefixes(table)?;
            let ids = Arc::make_mut(&mut read).fields.iter_mut();
            for field in ids.filter(|field| field.kind == FieldKind::Id) {
                field.former.clone_from(&own);
                field.former.retain(|prefix| *prefix != field.prefix);
                field.brought.clone_from(&carried);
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
        if let Some(database) = self.database(table)? {
            query = database_query::usable(&database, query, self.today());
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
        let places = self.every_place(page)?;
        let fields = self
            .database(table)?
            .map_or_else(Vec::new, |read| read.fields);
        for filter in waiting {
            let field = fields.iter().find(|field| field.id == filter.field);
            if let Some(linking) = field.and_then(|field| row_move::linking(field, &places)) {
                filter.matches = linking;
            }
        }
        Ok(query)
    }

    pub fn rows(
        &mut self,
        table: &BlockId,
        query: &database_query::RowQuery,
    ) -> Result<database_query::Rows, Error> {
        self.rows_for(&Permission::Owner, table, query)
    }

    pub(crate) fn rows_for(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        query: &database_query::RowQuery,
    ) -> Result<database_query::Rows, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let query = &database_query::checked(&database, query, self.today())?;
        if database_query::by_formula(&database, query) {
            return self.formula_page(reader, table, &database, query);
        }
        let filled = self.totals_filled(reader, table, &database, &query.totals)?;
        let gone = self.gone_links(
            reader,
            table,
            database_query::asked_links(&database, query.asked()),
        )?;
        let (_, index) = self.table_index(table)?;
        let order = index.order(&database, query, gone.clone());
        let mut rows = database_query::rows(index, &database, query, &order);
        let mut uses = Vec::new();
        if filled {
            let (all, used) = self.formula_rows(reader, table, &database, query, &[])?;
            rows.totals = total::compute(&all, &database.fields, &query.totals);
            uses = used;
        } else if !query.totals.is_empty() {
            let every = database_query::RowQuery {
                limit: usize::MAX,
                ..query.clone()
            };
            let mut totals = index.totals(&database, &every, gone, (None, Split::whole()));
            rows.totals = totals.pop().unwrap_or_default();
        }
        rows.uses = also(uses, self.fill_rows(reader, table, &mut rows.rows)?);
        Ok(rows)
    }

    pub fn row_ids(
        &mut self,
        table: &BlockId,
        query: &database_query::RowQuery,
    ) -> Result<Vec<RowId>, Error> {
        self.row_ids_for(&Permission::Owner, table, query)
    }

    pub(crate) fn row_ids_for(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        query: &database_query::RowQuery,
    ) -> Result<Vec<RowId>, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let query = &database_query::checked(&database, query, self.today())?;
        if database_query::by_formula(&database, query) {
            let (rows, _) = self.formula_rows(reader, table, &database, query, &[])?;
            let rows = rows.into_iter().skip(query.start).take(query.limit);
            return Ok(rows.map(|row| row.id).collect());
        }
        let gone = self.gone_links(
            reader,
            table,
            database_query::asked_links(&database, query.asked()),
        )?;
        let (_, index) = self.table_index(table)?;
        let order = index.order(&database, query, gone);
        let window = order.window(query.start, query.limit);
        Ok(window.map(|at| index.rows[at].id.clone()).collect())
    }

    pub fn one_row(&mut self, table: &BlockId, row: &RowId) -> Result<database_query::Rows, Error> {
        let fields = self.table_fields(table)?;
        let live: Vec<&FieldId> = fields.iter().map(|field| &field.id).collect();
        let (_, index) = self.table_index(table)?;
        let mut rows = database_query::search_rows(index, &live, Some(std::slice::from_ref(row)));
        let uses = self.fill_rows(&Permission::Owner, table, &mut rows)?;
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
        let query = &database_query::checked(&database, query, self.today())?;
        let grouped = [database.field(field)?];
        grouping::groupable(grouped[0])?;
        self.read_linked(&Permission::Owner, table, &grouped)?;
        let by_formula = database_query::computes(&database, query, &grouped);
        let (groups, rows, uses) = if by_formula
            || self.totals_filled(&Permission::Owner, table, &database, &query.totals)?
        {
            let mut query = query.clone();
            if !by_formula && query.limit == 0 {
                query.sorts.clear();
            }
            let (rows, uses) =
                self.formula_rows(&Permission::Owner, table, &database, &query, &grouped)?;
            let cells: Distinct = rows.iter().map(|row| row.value(field)).collect();
            let places = self.places(table, grouped[0], query.unit, query.empty_groups)?;
            let (mut groups, split) =
                grouping::groups(places, &query, cells.values(), cells.rows());
            if !query.totals.is_empty() {
                for (group, members) in groups.iter_mut().zip(split.members(cells.rows())) {
                    let members: Vec<_> = members.into_iter().map(|at| &rows[at]).collect();
                    group.totals = total::compute(&members, &database.fields, &query.totals);
                }
            }
            let mut rows = database_query::taken(rows, &grouping::picks(&groups));
            let used =
                self.completed(&Permission::Owner, table, &database, query.limit, &mut rows)?;
            (groups, rows, also(uses, used))
        } else {
            let links = database_query::asked_links(&database, query.asked());
            let gone = self.gone_links(&Permission::Owner, table, links)?;
            let (_, index) = self.database_index(table)?;
            let order = index.order(&database, query, gone.clone());
            let cells = index.distinct(field, &order);
            let places = self.places(table, grouped[0], query.unit, query.empty_groups)?;
            let rows = order.window(0, usize::MAX).map(|at| (cells.at(at), at));
            let (mut groups, split) = grouping::groups(places, query, cells.values(), rows);
            let (_, index) = self.database_index(table)?;
            let split = (Some((field, &*cells)), split);
            let totals = index.totals(&database, query, gone, split);
            for (group, totals) in groups.iter_mut().zip(totals) {
                group.totals = totals;
            }
            let mut rows = index.shown(&database, &grouping::picks(&groups));
            let uses = self.fill_rows(&Permission::Owner, table, &mut rows)?;
            (groups, rows, uses)
        };
        let mut groups = grouping::filled(groups, rows);
        self.name_groups(&Permission::Owner, &grouped, groups.iter_mut())?;
        self.was_about(table);
        Ok(Groups {
            groups,
            uses: also(uses, linked(&grouped)),
        })
    }

    pub fn sub_groups(
        &mut self,
        table: &BlockId,
        query: &database_query::RowQuery,
        field: &FieldId,
        sub: &SubGrouping,
    ) -> Result<SubGroups, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let query = &database_query::checked(&database, query, self.today())?;
        let grouped = [database.field(field)?, database.field(&sub.field)?];
        grouped.into_iter().try_for_each(grouping::groupable)?;
        self.read_linked(&Permission::Owner, table, &grouped)?;
        let limit = query.limit;
        let mut found = if database_query::computes(&database, query, &grouped) {
            let (rows, uses) =
                self.formula_rows(&Permission::Owner, table, &database, query, &grouped)?;
            let places = self.both_places(table, grouped, query.unit, query.empty_groups)?;
            let cells = [field, &sub.field]
                .map(|field| -> Distinct { rows.iter().map(|row| row.value(field)).collect() });
            let split = (0..rows.len()).map(|at| (cells.each_ref().map(|c| c.at(at)), at));
            let values = cells.each_ref().map(Distinct::values);
            let found = grouping::sub_groups(places, limit, sub, values, split);
            let mut rows = database_query::taken(rows, &found.picks());
            let used = self.completed(&Permission::Owner, table, &database, limit, &mut rows)?;
            found.filled(rows, also(uses, used))
        } else {
            let links = database_query::asked_links(&database, query.asked());
            let gone = self.gone_links(&Permission::Owner, table, links)?;
            let (_, index) = self.database_index(table)?;
            let order = index.order(&database, query, gone);
            let cells = [field, &sub.field].map(|field| index.distinct(field, &order));
            let places = self.both_places(table, grouped, query.unit, query.empty_groups)?;
            let rows = order.window(0, usize::MAX);
            let rows = rows.map(|at| (cells.each_ref().map(|c| c.at(at)), at));
            let values = cells.each_ref().map(|cells| cells.values());
            let found = grouping::sub_groups(places, limit, sub, values, rows);
            let (_, index) = self.database_index(table)?;
            let mut rows = index.shown(&database, &found.picks());
            let uses = self.fill_rows(&Permission::Owner, table, &mut rows)?;
            found.filled(rows, uses)
        };
        self.name_groups(&Permission::Owner, &grouped, found.named())?;
        self.was_about(table);
        found.uses = also(found.uses, linked(&grouped));
        Ok(found)
    }

    fn completed(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        database: &Database,
        limit: usize,
        rows: &mut Vec<database::Row>,
    ) -> Result<Vec<Used>, Error> {
        if limit == usize::MAX {
            self.finish_rows(reader, table, rows)?;
            return Ok(Vec::new());
        }
        let (whole, uses) = self.whole_rows(reader, table, database, rows)?;
        *rows = whole;
        Ok(uses)
    }

    pub(crate) fn table_fields(&mut self, table: &BlockId) -> Result<Vec<Field>, Error> {
        Ok(self
            .database(table)?
            .map_or_else(Vec::new, |database| database.fields))
    }

    pub(crate) fn fill_rows(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        rows: &mut [database::Row],
    ) -> Result<Vec<Used>, Error> {
        if rows.is_empty() {
            self.was_about(table);
            return Ok(Vec::new());
        }
        let uses = calculation::fill(self, table, rows, None)?;
        self.finish_rows(reader, table, rows)?;
        self.count_comments(table, rows)?;
        Ok(uses)
    }

    pub(crate) fn finish_rows(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        rows: &mut [database::Row],
    ) -> Result<(), Error> {
        let Some(database) = self.table_setup(table)? else {
            return Ok(());
        };
        let links = database.fields.iter();
        let links: Vec<&Field> = links.filter(|f| f.kind == FieldKind::Link).collect();
        let unnamed = |row: &database::Row, field: &Field| {
            let mut named = row.links.iter();
            named.all(|(id, _)| *id != field.id)
        };
        let mut wanted: HashMap<&BlockId, HashSet<&RowId>> = HashMap::new();
        for (field, target) in links.iter().filter_map(|f| Some((f, f.link.as_ref()?))) {
            for row in rows.iter().filter(|row| unnamed(row, field)) {
                if let Some(Cell::Links(linked)) = row.cell(&field.id) {
                    wanted.entry(target).or_default().extend(linked);
                }
            }
        }
        let mut names = HashMap::new();
        for (target, linked) in wanted {
            let linked: Vec<RowId> = linked.into_iter().cloned().collect();
            names.insert(target, self.row_names(reader, target, Some(&linked))?);
        }
        for field in &links {
            let known = field.link.as_ref().and_then(|target| names.get(target));
            for row in rows.iter_mut().filter(|row| unnamed(row, field)) {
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
        self.tell_own_waits(rows)?;
        if *reader == Permission::Owner {
            if database.fields.iter().any(|f| f.kind.from_history()) {
                let (_, index) = self.database_index(table)?;
                for row in rows.iter_mut() {
                    if let Some(entry) = index.at(&row.id) {
                        row.authors = entry.authors();
                    }
                }
            }
            self.count_shared(table, rows)?;
        }
        self.was_about(table);
        Ok(())
    }

    pub(crate) fn row_names(
        &mut self,
        reader: &Permission,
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
        let mut left: HashMap<BlockId, Vec<(RowId, RowId)>> = HashMap::new();
        for id in only.into_iter().flatten() {
            if let Some((there, row)) = index.moved.get(id) {
                let there = left.entry(there.clone()).or_default();
                there.push((id.clone(), row.clone()));
            }
        }
        let rows = database_query::search_rows(index, &live, only).into_iter();
        let named = rows.map(|row| {
            let linked = LinkedRow {
                table: table.clone(),
                name: shown(&row, title).unwrap_or_default(),
                shown_id: shown(&row, numbered),
                page: row.page,
                id: row.id.clone(),
                moved: None,
            };
            (row.id, linked)
        });
        let mut named: HashMap<RowId, LinkedRow> = named.collect();
        for (there, rows) in left {
            if !self.shows_table(reader, &there)? {
                continue;
            }
            let now: Vec<RowId> = rows.iter().map(|(_, row)| row.clone()).collect();
            let names = self.row_names(reader, &there, Some(&now))?;
            for (id, row) in rows {
                if let Some(known) = names.get(&row) {
                    let shown = LinkedRow {
                        table: table.clone(),
                        id: id.clone(),
                        moved: Some(there.clone()),
                        ..known.clone()
                    };
                    named.insert(id, shown);
                }
            }
        }
        Ok(named)
    }

    pub(crate) fn totals_filled(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        database: &Database,
        totals: &[total::FieldTotal],
    ) -> Result<bool, Error> {
        Ok(total::over_formula(database, totals)
            || !total::formula_links(database, totals).is_empty()
            || !self
                .gone_links(reader, table, total::links(database, totals))?
                .none())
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
        reader: &Permission,
        table: &BlockId,
        database: &Database,
        query: &database_query::RowQuery,
        grouped: &[&Field],
    ) -> Result<(Vec<database::Row>, Vec<Used>), Error> {
        let mut read = total::fields(&query.totals);
        let grouped = grouped.iter().map(|field| &field.id);
        read.extend(database_query::compared(query).chain(grouped).cloned());
        let read: Vec<FieldId> = database
            .fields
            .iter()
            .map(|field| &field.id)
            .filter(|field| query.limit == usize::MAX || read.contains(field))
            .cloned()
            .collect();
        self.read_columns(reader, table, database, query, &read)
    }

    pub(crate) fn matching_columns(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        database: &Database,
        query: &database_query::RowQuery,
        fields: &[FieldId],
    ) -> Result<(Vec<database::Row>, Vec<Used>), Error> {
        let mut read = fields.to_vec();
        read.extend(database_query::compared(query).cloned());
        read.sort_unstable();
        read.dedup();
        self.read_columns(reader, table, database, query, &read)
    }

    fn read_columns(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        database: &Database,
        query: &database_query::RowQuery,
        read: &[FieldId],
    ) -> Result<(Vec<database::Row>, Vec<Used>), Error> {
        let all = database_query::RowQuery {
            sorts: Vec::new(),
            ..query.clone()
        };
        let gone = self.gone_links(
            reader,
            table,
            database_query::asked_links(database, query.asked()),
        )?;
        let (_, index) = self.database_index(table)?;
        let mut rows = database_query::columns(index, database, &all, &gone, read);
        let mut uses = calculation::fill(self, table, &mut rows, Some(read))?;
        let links = total::formula_links(database, &query.totals);
        if !links.is_empty() || total::links(database, &query.totals).next().is_some() {
            self.finish_rows(reader, table, &mut rows)?;
            uses = also(uses, linked(&links));
        }
        let rows = database_query::matching(database, query, &Gone::default(), rows.into_iter());
        Ok((rows.into_iter().map(|(_, row)| row).collect(), uses))
    }

    fn formula_page(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        database: &Database,
        query: &database_query::RowQuery,
    ) -> Result<database_query::Rows, Error> {
        let (mut rows, uses) = self.formula_rows(reader, table, database, query, &[])?;
        let (count, totals) = (
            rows.len(),
            total::compute(&rows, &database.fields, &query.totals),
        );
        if query.limit == usize::MAX {
            rows.drain(..count.min(query.start));
            self.finish_rows(reader, table, &mut rows)?;
            return Ok(database_query::Rows {
                count,
                rows,
                totals,
                uses,
            });
        }
        let window = count.min(query.start)..count.min(query.start.saturating_add(query.limit));
        let (shown, of_shown) = self.whole_rows(reader, table, database, &rows[window])?;
        Ok(database_query::Rows {
            count,
            rows: shown,
            totals,
            uses: also(uses, of_shown),
        })
    }

    fn whole_rows(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        database: &Database,
        rows: &[database::Row],
    ) -> Result<(Vec<database::Row>, Vec<Used>), Error> {
        let ids: Vec<RowId> = rows.iter().map(|row| row.id.clone()).collect();
        let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
        let (_, index) = self.database_index(table)?;
        let mut whole = database_query::search_rows(index, &live, Some(&ids));
        let uses = self.fill_rows(reader, table, &mut whole)?;
        let whole: HashMap<&RowId, &database::Row> =
            whole.iter().map(|row| (&row.id, row)).collect();
        let shown = ids.iter().filter_map(|id| whole.get(id).copied().cloned());
        Ok((shown.collect(), uses))
    }

    pub(crate) fn all_rows(
        &mut self,
        reader: &Permission,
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
        let gone = self.gone_links(
            reader,
            table,
            database_query::asked_links(database, all.asked()),
        )?;
        let (_, index) = self.database_index(table)?;
        let order = index.order(database, &all, gone);
        let mut rows = database_query::rows(index, database, &all, &order);
        rows.uses = self.fill_rows(reader, table, &mut rows.rows)?;
        Ok(rows)
    }

    pub fn other_table_pages(&mut self, table: &BlockId, page: &PageId) -> Result<usize, Error> {
        let views = self
            .table_views(table)?
            .into_iter()
            .chain(self.joined_views(table)?);
        let mut pages: HashSet<_> = views.map(|(page, _)| page).collect();
        pages.remove(page);
        Ok(pages.len())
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
