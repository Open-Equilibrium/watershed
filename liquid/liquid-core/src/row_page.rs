use std::collections::{HashMap, HashSet};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::Transactable;
use automerge::{ActorId, AutoCommit, ROOT};

use crate::database::{Index, Indexed};
use crate::model::{self, BLOCKS, TABLE, TABLES, VIEWS, WRITTEN};
use crate::numbering;
use crate::revision::{Part, Parts};
use crate::row_move::{self, RowAt};
use crate::store::Store;
use crate::workspace::{Loaded, Workspace, Written};
use crate::{
    AreaId, BlockId, BlockKind, Changed, Dependent, Document, Error, FieldId, Mutation, PageId,
    Row, RowId, Used, chart, database,
};

const ROW: &str = "row";
const EXCERPT: usize = 200;
const CLOSED: &str = "This is the earlier Page of a row that was moved to another Area. It can be read, not changed.";
pub(crate) const FIXED: &str = "This Page belongs to a row: it is named by the row's first field and moves, is protected and is deleted with it.";

fn digest(table: &BlockId, row: &RowId) -> [u8; 16] {
    crate::id::digest(&format!("row-page/{table}/{row}"))
}

pub(crate) fn id_of(table: &BlockId, row: &RowId) -> PageId {
    let hex: String = digest(table, row)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    PageId::stored(&hex)
}

fn begin(device: &ActorId, table: &BlockId, row: &RowId) -> Result<Loaded, Error> {
    Loaded::begin(device, digest(table, row), |doc| {
        doc.put(ROOT, TABLE, table.as_str())?;
        doc.put(ROOT, ROW, row.as_str())?;
        model::create_maps(doc, &[BLOCKS, VIEWS])
    })
}

fn ever_added(doc: &mut AutoCommit) -> HashSet<RowId> {
    let mut added = HashSet::new();
    for change in doc.get_changes(&[]) {
        for op in change.decode().operations {
            if let (OpType::Make(_), Key::Map(key)) = (op.action, op.key) {
                added.extend(RowId::parse(&key));
            }
        }
    }
    added
}

fn ever_written(doc: &mut AutoCommit) -> HashSet<RowId> {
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
    written
        .iter()
        .filter_map(|entry| entries.get(entry))
        .map(|row| RowId::stored(row))
        .collect()
}

pub(crate) fn page_of(doc: &AutoCommit, table: &BlockId, row: &RowId) -> PageId {
    let kept = row_move::kept(doc, table, row).and_then(|kept| kept.page);
    kept.unwrap_or_else(|| id_of(table, row))
}

fn holder(doc: &AutoCommit, page: &PageId) -> Option<(BlockId, RowId)> {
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
            kept_page: None,
            comments: 0,
        }
    }

    pub(crate) fn page_in(&self, table: &BlockId) -> PageId {
        let kept = self.kept.as_ref().and_then(|kept| kept.page.clone());
        kept.unwrap_or_else(|| id_of(table, &self.id))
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
        let page = self.row_page(table, row)?;
        let mut users = Vec::new();
        for view in self.views(&page, 0, usize::MAX)? {
            if view.kind == BlockKind::Chart {
                users.extend(chart::users(self, &page, &view.block)?);
            }
        }
        users.sort();
        users.dedup();
        let mut found = Vec::new();
        for user in users {
            let name = match user {
                Used::Block(reader, _) if reader == page => continue,
                Used::Block(reader, block) => self
                    .views(&reader, 0, usize::MAX)?
                    .into_iter()
                    .find(|view| view.block == block)
                    .map(|view| view.title),
                Used::Table(reader) => self.table_name(&reader)?,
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
        let found = self.row_named(page)?;
        if let Some((table, row)) = &found {
            self.know(page, table, row)?;
        }
        Ok(found)
    }

    pub fn row_of(&mut self, page: &PageId) -> Result<Option<(BlockId, RowId)>, Error> {
        if let Some(home) = self.row_pages.get(page).cloned() {
            return self.home(page, &home);
        }
        if self.any_page(page).is_some() {
            return Ok(None);
        }
        let found = match self.doc(&Document::Page(page.clone())) {
            Ok(doc) => holder(doc, page),
            Err(Error::NotFound) => self.row_named(page)?,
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

    fn row_named(&mut self, page: &PageId) -> Result<Option<(BlockId, RowId)>, Error> {
        let mut unread = None;
        for table in self.tables()? {
            let found = self.visiting(Document::Table(table.id.clone()), |w| {
                let (_, index) = w.table_index(&table.id)?;
                let mut rows = index.rows.iter();
                let named = rows.find(|row| row.page_in(&table.id) == *page);
                Ok(named.map(|row| row.id.clone()))
            });
            match found {
                Ok(Some(row)) => return Ok(Some((table.id, row))),
                Ok(None) | Err(Error::NotFound) => {}
                Err(error) => unread = Some(error),
            }
        }
        unread.map_or(Ok(None), Err)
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

    pub(crate) fn refuse_row_page(&mut self, mutation: &Mutation) -> Result<(), Error> {
        if let Some(page) = mutation.page()
            && let Some(at) = self.row_of(page)?
            && self.closed(&at)?.as_ref() == Some(page)
        {
            return Err(Error::Refused(CLOSED.into()));
        }
        let pages: Vec<&PageId> = match mutation {
            Mutation::RenamePage { page, .. }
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

    fn holds_content(&mut self, page: &PageId) -> Result<bool, Error> {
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
            let holds = self.holds_content(&page)?;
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
        for (table, row) in self
            .rows_of(documents, parts)?
            .rows
            .difference(&before.rows)
        {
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
                parts.insert(table, Part::Rows { rows, named: false });
            }
        }
        Ok(written
            .touched
            .into_iter()
            .filter(|document| matches!(document, Document::Table(_) | Document::Workspace))
            .collect())
    }

    pub(crate) fn leave_row_page(
        &mut self,
        page: &PageId,
        written: &mut Written,
    ) -> Result<(), Error> {
        match self.doc(&Document::Page(page.clone())) {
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

    fn pages_belonging(
        &mut self,
        table: &BlockId,
        mut rows: Vec<RowId>,
    ) -> Result<Vec<PageId>, Error> {
        rows.sort();
        let mut pages = Vec::new();
        for row in rows {
            let doc = self.doc(&Document::Table(table.clone()))?;
            if let Some(moved) = row_move::moved(doc, table, &row) {
                let stays = self.table_name(table)?.is_some() && self.row_lives(&moved.to)?;
                pages.extend(moved.closed.filter(|_| !stays));
                continue;
            }
            let doc = self.doc(&Document::Table(table.clone()))?;
            let page = page_of(doc, table, &row);
            let elsewhere = page != id_of(table, &row)
                && self.row_of(&page)?.is_some_and(|(home, _)| home != *table);
            if !elsewhere {
                pages.push(page);
            }
        }
        Ok(pages)
    }

    pub(crate) fn all_row_pages(&mut self, table: &BlockId) -> Result<Vec<PageId>, Error> {
        let doc = match self.doc(&Document::Table(table.clone())) {
            Ok(doc) => doc,
            Err(Error::NotFound) => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let rows = ever_written(doc).into_iter().collect();
        self.pages_belonging(table, rows)
    }

    pub(crate) fn documents_of_gone_rows(
        &mut self,
        table: &BlockId,
    ) -> Result<Vec<Document>, Error> {
        let pages = self.all_row_pages(table)?.into_iter().map(Document::Page);
        let mut documents: Vec<Document> = pages.collect();
        let added = match self.doc(&Document::Table(table.clone())) {
            Ok(doc) => ever_added(doc),
            Err(Error::NotFound) => HashSet::new(),
            Err(error) => return Err(error),
        };
        let added = self.pages_belonging(table, added.into_iter().collect())?;
        documents.extend(added.into_iter().map(Document::Comments));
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

    pub(crate) fn copy_row_pages(
        &mut self,
        from: &BlockId,
        to: &BlockId,
        written: &mut Written,
    ) -> Result<(), Error> {
        let rows: Vec<RowId> = self.table_index(from)?.1.written_rows().cloned().collect();
        for (document, doc) in written.new.drain(..) {
            self.docs.insert(document, Loaded::new(doc, 0));
        }
        for row in rows {
            let source = self.row_page(from, &row)?;
            let target = self.row_page(to, &row)?;
            self.copy_views(&source, &target, None, written)?;
        }
        Ok(())
    }

    pub(crate) fn live_table_area(&mut self, table: &BlockId) -> Result<AreaId, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let entry = model::live(doc, TABLES, table.as_str()).ok_or(Error::NotFound)?;
        Ok(AreaId::stored(
            &model::string(doc, &entry, model::AREA).unwrap_or_default(),
        ))
    }
}
