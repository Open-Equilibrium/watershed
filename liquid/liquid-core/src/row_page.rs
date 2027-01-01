use std::collections::{BTreeSet, HashMap, HashSet};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::{ActorId, AutoCommit, ROOT, ReadDoc};

use crate::database::{Index, Indexed};
use crate::model::{self, BLOCKS, TABLE, TABLES, VIEWS, WRITTEN};
use crate::numbering;
use crate::revision::{Part, Parts};
use crate::root_map;
use crate::row_move::{self, RowAt};
use crate::store::Store;
use crate::workspace::{Loaded, Workspace, Written};
use crate::{
    AreaId, BlockId, BlockKind, Changed, Dependent, Document, Error, FieldId, Mutation, PageId,
    Row, RowId, Used, chart, database,
};

const ROW: &str = "row";
const EXCERPT: usize = 200;
pub(crate) const CLOSED: &str = "This is the earlier Page of a row that was moved to another Area. It can be read, not changed.";
pub(crate) const FIXED: &str = "This Page belongs to a row: it is named by the row's first field and moves, is protected and is deleted with it.";

fn digest(table: &BlockId, row: &RowId) -> [u8; 16] {
    root_map::seed_of(&["row-page/", table.as_str(), "/", row.as_str()])
}

pub(crate) fn id_of(table: &BlockId, row: &RowId) -> PageId {
    let digest = u128::from_be_bytes(digest(table, row));
    PageId::stored(&format!("{digest:032x}"))
}

fn begin(device: &ActorId, table: &BlockId, row: &RowId) -> Result<Loaded, Error> {
    let fields = [(TABLE, table.as_str()), (ROW, row.as_str())];
    let doc = root_map::begin(digest(table, row), &fields, &[BLOCKS, VIEWS])?;
    Ok(Loaded::new(model::written_by(device, doc)?, 0))
}

#[derive(Default)]
struct EverRows {
    added: BTreeSet<RowId>,
    written: BTreeSet<RowId>,
}

fn ever_rows(doc: &mut AutoCommit) -> EverRows {
    let mut entries: HashMap<OpId, String> = HashMap::new();
    let mut written = Vec::new();
    for change in doc.get_changes(&[]) {
        let change = change.decode();
        for (at, op) in (change.start_op.get()..).zip(change.operations) {
            let Key::Map(key) = op.key else {
                continue;
            };
            if matches!(op.action, OpType::Make(_)) {
                entries.insert(OpId(at, change.actor_id.clone()), key.to_string());
            } else if key == WRITTEN
                && let ObjectId::Id(entry) = op.obj
            {
                written.push(entry);
            }
        }
    }
    let written = written.iter().filter_map(|entry| entries.get(entry));
    EverRows {
        written: written.map(|row| RowId::stored(row)).collect(),
        added: entries
            .values()
            .filter_map(|row| RowId::parse(row))
            .collect(),
    }
}

pub(crate) fn page_of(doc: &AutoCommit, table: &BlockId, row: &RowId) -> PageId {
    let kept = row_move::kept(doc, table, row).and_then(|kept| kept.page);
    kept.unwrap_or_else(|| id_of(table, row))
}

pub(crate) fn holder(doc: &AutoCommit, page: &PageId) -> Option<(BlockId, RowId)> {
    let table = BlockId::stored(&model::string(doc, &ROOT, TABLE)?);
    let row = RowId::stored(&model::string(doc, &ROOT, ROW)?);
    (id_of(&table, &row) == *page).then_some((table, row))
}

impl Row {
    pub(crate) fn page_in(&self, table: &BlockId) -> PageId {
        let kept = self.kept_page.clone();
        kept.unwrap_or_else(|| id_of(table, &self.id))
    }
}

impl Indexed {
    pub(crate) fn stored_row(&self) -> Row {
        let cells = self.cells.iter();
        Row {
            id: self.id.clone(),
            cells: cells
                .map(|(field, cell)| (FieldId::stored(field), cell.clone()))
                .collect(),
            computed: Vec::new(),
            links: Vec::new(),
            page: self.written,
            authors: [None; 2],
            kept_page: None,
            comments: 0,
            marks: (self.marks.iter())
                .map(|(field, mark)| (FieldId::stored(field), mark.clone()))
                .collect(),
            outside: self.outside,
        }
    }

    pub(crate) fn page_in(&self, table: &BlockId) -> PageId {
        let kept = self.kept_page().cloned();
        kept.unwrap_or_else(|| id_of(table, &self.id))
    }

    fn kept_page(&self) -> Option<&PageId> {
        self.kept.as_ref()?.page.as_ref()
    }
}

impl Index {
    pub(crate) fn pages(&self, table: &BlockId) -> impl Iterator<Item = PageId> {
        self.rows.iter().map(|row| row.page_in(table))
    }

    pub(crate) fn written_pages(&self, table: &BlockId) -> impl Iterator<Item = PageId> {
        let written = self.rows.iter().filter(|row| row.written);
        written.map(|row| row.page_in(table))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowPlace {
    pub page: PageId,
    pub area: AreaId,
    pub table: BlockId,
    pub row: RowId,
    pub title: String,
    pub written: bool,
    pub moved_to: Option<(BlockId, RowId)>,
}

#[derive(Clone)]
pub(crate) struct Home {
    first: RowAt,
    seen: RowAt,
}

#[derive(Default)]
pub(crate) struct Held {
    rows: HashSet<(BlockId, RowId)>,
    prefixes: HashSet<(BlockId, FieldId, String)>,
}

impl<S: Store> Workspace<S> {
    pub fn row_place(&mut self, page: &PageId) -> Result<Option<RowPlace>, Error> {
        let Some((table, row)) = self.row_of(page)? else {
            return Ok(None);
        };
        if self.table_name(&table)?.is_some() && self.reads_closed(page, &table, &row)? {
            return Ok(Some(RowPlace {
                page: page.clone(),
                area: self.live_table_area(&table)?,
                title: self.row_title(&table, &row)?,
                moved_to: Some(self.living(&table, &row)?),
                table,
                row,
                written: true,
            }));
        }
        let index = match self.table_index(&table) {
            Ok((_, index)) => index,
            Err(Error::NotFound) => return Ok(None),
            Err(error) => return Err(error),
        };
        let Some(written) = index
            .rows
            .iter()
            .find(|known| known.id == row)
            .map(|known| known.written)
        else {
            return Ok(None);
        };
        Ok(Some(RowPlace {
            page: page.clone(),
            area: self.live_table_area(&table)?,
            title: self.row_title(&table, &row)?,
            table,
            row,
            written,
            moved_to: None,
        }))
    }

    pub fn place_of_row(
        &mut self,
        table: &BlockId,
        row: &RowId,
    ) -> Result<Option<RowPlace>, Error> {
        let (table, row) = self.living(table, row)?;
        match self.row_page(&table, &row) {
            Ok(page) => self.row_place(&page),
            Err(Error::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn page_excerpt(&mut self, page: &PageId) -> Result<Option<String>, Error> {
        let (doc, order) = self.page(page)?;
        Ok(order
            .placed_views()
            .filter(|view| view.kind == BlockKind::Section)
            .filter_map(|view| model::section_text(doc, view.block.as_str()))
            .find_map(|text| {
                let line = text.lines().find(|line| !line.trim().is_empty())?;
                Some(line.trim().chars().take(EXCERPT).collect())
            }))
    }

    pub fn row_dependents(
        &mut self,
        table: &BlockId,
        row: &RowId,
    ) -> Result<Vec<Dependent>, Error> {
        let change = Mutation::RemoveRow {
            block: table.clone(),
            row: row.clone(),
        };
        let page = self.row_page(table, row)?;
        self.lost_with(&change, &[page])
    }

    pub(crate) fn lost_with(
        &mut self,
        change: &Mutation,
        pages: &[PageId],
    ) -> Result<Vec<Dependent>, Error> {
        let mut found = Vec::new();
        for taken in self.tables_taken(change)? {
            let name = self.table_name(&taken)?;
            found.extend(name.map(|name| Dependent::Table(taken, name)));
        }
        let mut users = Vec::new();
        for page in pages {
            for view in self.views(page, 0, usize::MAX)? {
                if view.kind == BlockKind::Chart {
                    users.extend(chart::users(self, page, &view.block)?);
                }
            }
        }
        users.sort();
        users.dedup();
        for user in users {
            let name = match user {
                Used::Block(reader, _) if pages.contains(&reader) => continue,
                Used::Block(reader, block) => self
                    .views(&reader, 0, usize::MAX)?
                    .into_iter()
                    .find(|view| view.block == block)
                    .map(|view| view.title),
                Used::Table(reader) => self.table_name(&reader)?,
                Used::Source(_) | Used::Today | Used::Minute => None,
            };
            found.extend(name.map(Dependent::Calculation));
        }
        Ok(found)
    }

    pub fn row_page(&mut self, table: &BlockId, row: &RowId) -> Result<PageId, Error> {
        let doc = self.table_doc(table)?;
        database::row_exists(doc, table, row)?;
        let page = page_of(doc, table, row);
        if !self.row_pages.contains_key(&page) {
            if self.any_page(&page).is_some() {
                return Err(crate::id::taken());
            }
            self.know(&page, table, row)?;
        }
        Ok(page)
    }

    fn know(&mut self, page: &PageId, table: &BlockId, row: &RowId) -> Result<(), Error> {
        let at = (table.clone(), row.clone());
        let doc = self.doc(&Document::Table(table.clone()))?;
        let mut from = row_move::kept(doc, table, row).map_or_else(Vec::new, |kept| kept.from);
        from.push(at.clone());
        let first = from
            .into_iter()
            .find(|(table, row)| id_of(table, row) == *page);
        let first = first.unwrap_or_else(|| at.clone());
        self.row_pages
            .insert(page.clone(), Home { first, seen: at });
        Ok(())
    }

    fn reads_closed(&mut self, page: &PageId, table: &BlockId, row: &RowId) -> Result<bool, Error> {
        let at = (table.clone(), row.clone());
        if self.closed(&at)?.as_ref() != Some(page) {
            return Ok(false);
        }
        let now = self.living(table, row)?;
        self.row_lives(&now)
    }

    fn standing(&mut self, page: &PageId, at: RowAt) -> Result<Option<RowAt>, Error> {
        let doc = self.held(&Document::Table(at.0.clone()))?;
        let own = doc.is_none_or(|doc| page_of(doc, &at.0, &at.1) == *page);
        match own {
            true => Ok(Some(at)),
            false => self.closing(page, &at),
        }
    }

    fn home(&mut self, page: &PageId, home: &Home) -> Result<Option<RowAt>, Error> {
        for (table, row) in [&home.first, &home.seen] {
            let at = self.living(table, row)?;
            let Some(doc) = self.held(&Document::Table(at.0.clone()))? else {
                continue;
            };
            if (table, row) == (&home.first.0, &home.first.1)
                || database::row_exists(doc, &at.0, &at.1).is_ok()
            {
                return self.standing(page, at);
            }
        }
        let found = self.row_named(page, false)?;
        if let Some((table, row)) = &found {
            self.know(page, table, row)?;
        }
        Ok(found)
    }

    pub fn row_of(&mut self, page: &PageId) -> Result<Option<(BlockId, RowId)>, Error> {
        self.row_keeping(page, false)
    }

    pub(crate) fn row_keeping(
        &mut self,
        page: &PageId,
        moved: bool,
    ) -> Result<Option<(BlockId, RowId)>, Error> {
        if let Some(home) = self.row_pages.get(page).cloned() {
            return self.home(page, &home);
        }
        if self.any_page(page).is_some() {
            return Ok(None);
        }
        let found = match self.doc(&Document::Page(page.clone())) {
            Ok(doc) => holder(doc, page),
            Err(Error::NotFound) => self.row_named(page, moved)?,
            Err(error) => return Err(error),
        };
        let Some((table, row)) = found else {
            return Ok(None);
        };
        let at = (table, row);
        let home = match self.held(&Document::Table(at.0.clone()))? {
            Some(_) => {
                self.know(page, &at.0, &at.1)?;
                self.row_pages[page].clone()
            }
            None => Home {
                first: at.clone(),
                seen: at,
            },
        };
        self.row_pages.insert(page.clone(), home.clone());
        self.home(page, &home)
    }

    pub(crate) fn row_named(
        &mut self,
        page: &PageId,
        moved: bool,
    ) -> Result<Option<(BlockId, RowId)>, Error> {
        let mut unread = None;
        let mut closed = None;
        for table in self.every_table()? {
            let found = self.visiting(Document::Table(table.id.clone()), |w| {
                let (doc, index) = w.table_index(&table.id)?;
                let mut rows = index.rows.iter();
                let named = rows.find(|row| match row.kept_page() {
                    Some(kept) => kept == page,
                    None => !moved && id_of(&table.id, &row.id) == *page,
                });
                Ok(match named {
                    Some(row) => (Some(row.id.clone()), None),
                    None => (None, row_move::closed_as(doc, &table.id, page)),
                })
            });
            match found {
                Ok((Some(row), _)) => return Ok(Some((table.id, row))),
                Ok((None, row)) => closed = closed.or(row.map(|row| (table.id, row))),
                Err(Error::NotFound) => {}
                Err(error) => unread = Some(error),
            }
        }
        match closed {
            Some(at) => Ok(Some(at)),
            None => unread.map_or(Ok(None), Err),
        }
    }

    pub(crate) fn was_row_page(&mut self, page: &PageId) -> Result<bool, Error> {
        let mut unread = None;
        for (table, _) in model::children(self.doc(&Document::Workspace)?, TABLES) {
            let table = BlockId::stored(&table);
            let within = Document::Table(table.clone());
            let found = self.visiting(within.clone(), |w| {
                let doc = w.doc(&within)?;
                let entry = database::any_entry(doc, &table);
                let rows = entry.and_then(|entry| model::child(doc, &entry, database::ROWS));
                let mut rows = rows.map(|rows| doc.keys(&rows)).into_iter().flatten();
                Ok::<_, Error>(rows.any(|row| id_of(&table, &RowId::stored(&row)) == *page))
            });
            match found {
                Ok(true) => return Ok(true),
                Ok(false) | Err(Error::NotFound) => {}
                Err(error) => unread = Some(error),
            }
        }
        unread.map_or(Ok(false), Err)
    }

    pub(crate) fn live_row_page(&mut self, page: &PageId) -> Result<Option<BlockId>, Error> {
        match self.table_of_row_page(page) {
            Err(Error::NotFound) => Ok(None),
            found => found,
        }
    }

    pub(crate) fn row_title(&mut self, table: &BlockId, row: &RowId) -> Result<String, Error> {
        let doc = self.doc(&Document::Table(table.clone()))?;
        let read = database::read(doc, table)?;
        let title = read.as_ref().and_then(database::Database::title);
        Ok(title.map_or_else(String::new, |title| {
            database::any_cell(doc, table, row, title)
                .map(|cell| cell.text(title))
                .unwrap_or_default()
        }))
    }

    pub(crate) fn titled_row_pages(
        &mut self,
        table: &BlockId,
    ) -> Result<Vec<(PageId, String)>, Error> {
        let (doc, index) = self.table_index(table)?;
        let read = database::read(doc, table)?;
        let first = read.as_ref().and_then(database::Database::title);
        Ok(index
            .rows
            .iter()
            .filter(|row| row.written)
            .map(|row| {
                let title =
                    first.and_then(|first| Some(row.cells.get(first.id.as_str())?.text(first)));
                (row.page_in(table), title.unwrap_or_default())
            })
            .collect())
    }

    pub fn row_page_title(&mut self, page: &PageId) -> Result<Option<String>, Error> {
        match self.row_of(page)? {
            Some((table, row)) => self.row_title(&table, &row).map(Some),
            None => Ok(None),
        }
    }

    pub(crate) fn unwritten_row_page(&self, page: &PageId) -> Result<Loaded, Error> {
        let (table, row) = &self.row_pages.get(page).ok_or(Error::NotFound)?.first;
        begin(&self.device, table, row)
    }

    pub(crate) fn table_of_row_page(&mut self, page: &PageId) -> Result<Option<BlockId>, Error> {
        let Some((table, row)) = self.row_of(page)? else {
            return Ok(None);
        };
        let exists = database::row_exists(self.table_doc(&table)?, &table, &row);
        if exists.is_err() && !self.reads_closed(page, &table, &row)? {
            return exists.map(|()| None);
        }
        Ok(Some(table))
    }

    pub(crate) fn is_closed(&mut self, page: &PageId) -> Result<bool, Error> {
        let at = self.row_of(page)?;
        let closed = at.map(|at| self.closed(&at)).transpose()?.flatten();
        Ok(closed.as_ref() == Some(page))
    }

    pub(crate) fn refuse_row_page(&mut self, mutation: &Mutation) -> Result<(), Error> {
        if let Some(page) = mutation.page()
            && self.is_closed(page)?
        {
            return Err(Error::Refused(CLOSED.into()));
        }
        let pages: Vec<&PageId> = match mutation {
            Mutation::RenamePage { page, .. }
            | Mutation::SetPageSpelling { page, .. }
            | Mutation::SetPageIcon { page, .. }
            | Mutation::DeletePage { page }
            | Mutation::ProtectPage { page, .. }
            | Mutation::UnprotectPage { page }
            | Mutation::DuplicatePage {
                page,
                template: false,
                ..
            } => vec![page],
            Mutation::MovePage { page, parent, .. } => {
                std::iter::once(page).chain(parent.as_ref()).collect()
            }
            _ => return Ok(()),
        };
        for page in pages {
            if self.row_of(page)?.is_some() {
                return Err(Error::Refused(FIXED.into()));
            }
        }
        Ok(())
    }

    pub(crate) fn holds_content(&mut self, page: &PageId) -> Result<bool, Error> {
        let (doc, order) = self.page(page)?;
        Ok(order.placed_views().any(|view| {
            view.kind != BlockKind::Section
                || model::section_text(doc, view.block.as_str())
                    .is_some_and(|text| text.chars().any(|c| c != '\n'))
        }))
    }

    pub(crate) fn mark_row_pages(&mut self, written: &mut Written) -> Result<(), Error> {
        let pages: Vec<PageId> = written
            .touched
            .iter()
            .filter_map(|document| match document {
                Document::Page(page) => Some(page.clone()),
                _ => None,
            })
            .collect();
        for page in pages {
            if holder(self.page_doc(&page)?, &page).is_none() {
                continue;
            }
            let Some((table, row)) = self.row_of(&page)? else {
                continue;
            };
            let holds = self.holds_content(&page)?
                || match self
                    .live_table_area(&table)
                    .and_then(|area| self.under_pages(&area, &HashSet::from([page.clone()])))
                {
                    Ok(placed) => !placed.is_empty(),
                    Err(Error::NotFound) => false,
                    Err(Error::Document(_) | Error::Storage(_)) => continue,
                    Err(error) => return Err(error),
                };
            let (doc, index) = match self.database_index(&table) {
                Ok(found) => found,
                Err(Error::NotFound) => continue,
                Err(error) => return Err(error),
            };
            if database::mark_row(doc, index, &table, &row, holds)? {
                let table_document = Document::Table(table.clone());
                if !written.touched.contains(&table_document) {
                    written.touched.push(table_document);
                }
                let changed = Changed::Table(table);
                if !written.changed.contains(&changed) {
                    written.changed.push(changed);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn rows_of(&mut self, documents: &[Document], parts: &Parts) -> Result<Held, Error> {
        let mut held = Held::default();
        for document in documents {
            let Document::Table(table) = document else {
                continue;
            };
            let (doc, index) = match self.database_index(table) {
                Err(Error::NotFound) => continue,
                found => found?,
            };
            let rows: Vec<RowId> = match parts.get(document) {
                Some(Part::Rows { rows, .. }) => {
                    let named = index.named(rows).into_iter();
                    named.map(|row| row.id.clone()).collect()
                }
                _ => index.row_ids(),
            };
            let prefixes = numbering::prefixes(doc, table)?.into_iter();
            held.rows
                .extend(rows.into_iter().map(|row| (table.clone(), row)));
            held.prefixes
                .extend(prefixes.map(|(field, prefix)| (table.clone(), field, prefix)));
        }
        Ok(held)
    }

    pub(crate) fn remark_row_pages(
        &mut self,
        documents: &[Document],
        before: &Held,
        parts: &mut Parts,
    ) -> Result<Vec<Document>, Error> {
        for document in documents {
            self.reread(document, parts.get(document))?;
        }
        let mut written = Written {
            touched: documents.to_vec(),
            ..Written::default()
        }
        .also(self.settle_ids(documents, Some(&before.prefixes))?);
        if written.touched.contains(&Document::Workspace)
            && !documents.contains(&Document::Workspace)
        {
            let none = Part::Entries(HashSet::new());
            parts.insert(Document::Workspace, none);
        }
        let after = self.rows_of(documents, parts)?;
        for (table, row) in &after.rows {
            let (_, index) = self.database_index(table)?;
            if index.moved.contains_key(row)
                || index.at(row).is_some_and(|row| row.kept.is_some())
                    && !self.owns_arrival(table, row)?
            {
                return Err(Error::Conflict);
            }
        }
        for (table, row) in after.rows.difference(&before.rows) {
            let doc = self.doc(&Document::Table(table.clone()))?;
            let page = Document::Page(page_of(doc, table, row));
            if !self.store.chunks(&page)?.is_empty() {
                written.touched.push(page);
            }
        }
        self.mark_row_pages(&mut written)?;
        for document in &written.touched {
            let Document::Page(page) = document else {
                continue;
            };
            let Some((table, row)) = self.row_of(page)? else {
                continue;
            };
            let table = Document::Table(table);
            if let Some(Part::Rows { rows, .. }) = parts.get_mut(&table) {
                rows.push(row);
            } else if !documents.contains(&table) {
                let rows = vec![row];
                parts.insert(
                    table,
                    Part::Rows {
                        rows,
                        named: false,
                        read: Default::default(),
                    },
                );
            }
        }
        Ok(written
            .touched
            .into_iter()
            .filter(|document| !matches!(document, Document::Page(_)))
            .collect())
    }

    pub(crate) fn leave_row_page(
        &mut self,
        page: &PageId,
        written: &mut Written,
    ) -> Result<(), Error> {
        let document = Document::Page(page.clone());
        if !self.docs.contains_key(&document) && !self.is_stored(&document)? {
            return Ok(());
        }
        match self.doc(&document) {
            Ok(_) => self.leave_page(page, written),
            Err(Error::NotFound) => Ok(()),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn fill_row_page(
        &mut self,
        table: &BlockId,
        row: &RowId,
        template: &PageId,
    ) -> Result<Option<(Mutation, Written)>, Error> {
        let page = self.row_page(table, row)?;
        if self.holds_content(&page)? {
            return Ok(None);
        }
        let mut written = self.write_insert_template(&page, None, template)?;
        self.mark_row_pages(&mut written)?;
        let made = Mutation::InsertTemplate {
            page,
            after: None,
            template: template.clone(),
        };
        Ok(Some((made, written)))
    }

    pub(crate) fn owns_arrival(&mut self, table: &BlockId, row: &RowId) -> Result<bool, Error> {
        let doc = self.doc(&Document::Table(table.clone()))?;
        if row_move::moved(doc, table, row).is_some()
            || database::any_row(doc, table, row).is_some_and(|entry| model::is_undone(doc, &entry))
        {
            return Ok(false);
        }
        if let Some(kept) = row_move::kept(doc, table, row) {
            for (from, was) in kept.from {
                if let Some(origin) = self.held(&Document::Table(from.clone()))?
                    && row_move::moved(origin, &from, &was)
                        .is_none_or(|m| m.to.0 != *table || m.to.1 != *row)
                {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    fn pages_belonging(
        &mut self,
        table: &BlockId,
        rows: BTreeSet<RowId>,
    ) -> Result<Vec<PageId>, Error> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let lives = self.table_name(table)?.is_some();
        let doc = self.doc(&Document::Table(table.clone()))?;
        let mut pages = Vec::new();
        let mut closed = HashSet::new();
        for (row, _) in row_move::all_moved(doc, table) {
            let at = (table.clone(), row);
            if let Some(page) = self.closed(&at)?
                && lives
                && self.reads_closed(&page, &at.0, &at.1)?
            {
                closed.insert(page);
            }
        }
        for row in rows {
            let doc = self.doc(&Document::Table(table.clone()))?;
            if let Some(moved) = row_move::moved(doc, table, &row) {
                pages.extend(moved.closed);
                continue;
            }
            let page = page_of(doc, table, &row);
            if page == id_of(table, &row) || self.owns_arrival(table, &row)? {
                pages.push(page);
            }
        }
        pages.retain(|page| !closed.contains(page));
        Ok(pages)
    }

    fn ever_rows(&mut self, table: &BlockId) -> Result<EverRows, Error> {
        match self.doc(&Document::Table(table.clone())) {
            Ok(doc) => Ok(ever_rows(doc)),
            Err(Error::NotFound) => Ok(EverRows::default()),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn all_row_pages(&mut self, table: &BlockId) -> Result<Vec<PageId>, Error> {
        let rows = self.ever_rows(table)?.written;
        self.pages_belonging(table, rows)
    }

    pub(crate) fn documents_of_gone_rows(
        &mut self,
        table: &BlockId,
    ) -> Result<Vec<Document>, Error> {
        let EverRows { mut added, written } = self.ever_rows(table)?;
        added.extend(written);
        let pages = self.pages_belonging(table, added)?.into_iter();
        let mut documents: Vec<Document> = pages
            .flat_map(|page| [Document::Page(page.clone()), Document::Comments(page)])
            .collect();
        if self.table_name(table)?.is_some() {
            let live: HashSet<PageId> = self.table_index(table)?.1.pages(table).collect();
            documents.retain(|document| match document {
                Document::Page(page) | Document::Comments(page) => !live.contains(page),
                _ => true,
            });
        }
        let mut kept = Vec::new();
        for document in documents {
            if self.is_stored(&document)? {
                kept.push(document);
            }
        }
        Ok(kept)
    }

    pub(crate) fn live_table_area(&mut self, table: &BlockId) -> Result<AreaId, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let entry = model::live(doc, TABLES, table.as_str()).ok_or(Error::NotFound)?;
        Ok(AreaId::stored(
            &model::string(doc, &entry, model::AREA).unwrap_or_default(),
        ))
    }
}
