use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::database_query;
use crate::linked_from::{link_entry, target};
use crate::row_page::{holder, id_of};
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::{
    BlockId, BlockKind, Cell, Changed, Created, Document, Error, Field, FieldId, Found, Hit,
    INDEX_VERSION, IndexEntry, IndexWrite, Mutation, PageId, Permission, RowId, SourceId, ViewId,
    database, model, search_words,
};

pub(crate) fn row_key(table: &BlockId, row: &RowId) -> String {
    format!("{table}/{row}")
}

pub(crate) fn removed_row(table: &BlockId, row: &RowId) -> IndexWrite {
    removed(Found::Row, &row_key(table, row))
}

impl database::Indexed {
    pub(crate) fn holder_entry(&self, table: &BlockId) -> Option<IndexWrite> {
        let kept = self.kept.as_ref()?;
        let page = kept.page.as_ref()?;
        let (first, row) = kept.from.iter().find(|(t, r)| id_of(t, r) == *page)?;
        Some(IndexWrite {
            found: Found::Holder,
            id: format!("{page}/{table}/{}", self.id),
            entry: Some(IndexEntry {
                page: Some(page.clone()),
                table: Some(table.clone()),
                text: row_key(first, row),
            }),
        })
    }

    pub(crate) fn left_holder(&self, table: &BlockId) -> Option<IndexWrite> {
        let held = self.holder_entry(table)?;
        Some(removed(Found::Holder, &held.id))
    }
}

fn row_text(fields: &[Field], row: &database::Row) -> String {
    fields
        .iter()
        .filter_map(|field| {
            let shown = match row.links.iter().find(|(id, _)| id == &field.id) {
                Some((_, linked)) => crate::database::joined(linked),
                None => row
                    .cell(&field.id)
                    .filter(|cell| !matches!(cell, Cell::Checkbox(_) | Cell::Id(_)))
                    .map(|cell| cell.text(field))
                    .unwrap_or_default(),
            };
            (!shown.is_empty()).then_some(shown)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn page_entry(page: &PageId, title: &str) -> IndexWrite {
    IndexWrite {
        found: Found::Page,
        id: page.to_string(),
        entry: Some(IndexEntry {
            page: Some(page.clone()),
            table: None,
            text: title.to_string(),
        }),
    }
}

pub(crate) fn removed(found: Found, id: &str) -> IndexWrite {
    IndexWrite {
        found,
        id: id.to_string(),
        entry: None,
    }
}

pub(crate) fn unindexed(
    store: &mut impl Store,
    found: Found,
    id: &str,
) -> Result<Vec<IndexWrite>, Error> {
    if found != Found::Text {
        return Ok(vec![removed(found, id)]);
    }
    Ok(store
        .indexed(found, id)?
        .iter()
        .map(|(row, _)| removed(found, row))
        .chain([removed(Found::Link, id)])
        .collect())
}

pub(crate) fn table_entry(table: &BlockId, name: Option<&str>) -> IndexWrite {
    IndexWrite {
        found: Found::Table,
        id: table.to_string(),
        entry: name.map(|name| IndexEntry {
            page: None,
            table: None,
            text: name.to_string(),
        }),
    }
}

fn changed_tables(written: &Written) -> impl Iterator<Item = BlockId> {
    written.changed.iter().filter_map(|changed| match changed {
        Changed::Table(table) => Some(table.clone()),
        _ => None,
    })
}

impl<S: Store> Workspace<S> {
    pub fn search(&mut self, query: &str, found: Found, limit: usize) -> Result<Vec<Hit>, Error> {
        self.search_each(query, &[found], limit)
    }

    pub fn search_each(
        &mut self,
        query: &str,
        kinds: &[Found],
        limit: usize,
    ) -> Result<Vec<Hit>, Error> {
        if query.chars().count() > database_query::MAX_FILTER_TEXT {
            return Err(Error::TooLong);
        }
        let words = search_words(query);
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let mut matched = self
            .store
            .matched(&words, kinds, limit)?
            .into_iter()
            .peekable();
        let mut all = Vec::new();
        for found in kinds {
            let mut hits = match found {
                Found::Row => self.id_hits(query)?,
                _ => Vec::new(),
            };
            let mut named: HashSet<String> = hits.iter().map(|hit| hit.id.clone()).collect();
            while let Some((_, hit)) = matched.next_if(|(kind, _)| kind == found) {
                if hits.len() < limit
                    && named.insert(hit.id.clone())
                    && let Some(text) = self.store.matched_text(&words, *found, &hit.id)?
                {
                    hits.push(Hit {
                        found: *found,
                        id: hit.id,
                        page: hit.page,
                        text,
                        shown_id: None,
                    });
                }
            }
            hits.truncate(limit);
            for hit in &mut hits {
                match found {
                    Found::Comment => hit.id = crate::comment::id_of_entry(&hit.id).to_string(),
                    Found::Source => hit.text = self.source_content(&SourceId::stored(&hit.id))?.0,
                    _ => {}
                }
            }
            all.append(&mut hits);
        }
        Ok(all)
    }

    pub(crate) fn ensure_index(&mut self) -> Result<(), Error> {
        if self.store.index_version()? >= INDEX_VERSION {
            return Ok(());
        }
        let mut old = HashSet::new();
        for found in [Found::Row, Found::Text, Found::Link, Found::Holder] {
            old.extend(
                self.store
                    .indexed_of(found)?
                    .into_iter()
                    .map(|(id, _)| (found, id)),
            );
        }
        let mut track = |writes: &[IndexWrite]| {
            for write in writes {
                old.remove(&(write.found, write.id.clone()));
            }
        };
        let mut complete = true;
        for area in self.all_areas()? {
            let sources: Vec<IndexWrite> = self
                .sources(&area.id)?
                .iter()
                .map(|source| crate::source::source_entry(&source.id, Some(&source.name)))
                .collect();
            self.store.index(&sources, None)?;
            for page in self.pages(&area.id)? {
                let mut writes = vec![page_entry(&page.id, &page.title)];
                for found in [
                    self.page_text(&page.id),
                    self.comment_writes(&page.id, None),
                ] {
                    match found {
                        Ok(found) => writes.extend(found),
                        Err(_) => complete = false,
                    }
                }
                self.close_page(&page.id);
                track(&writes);
                self.store.index(&writes, None)?;
            }
        }
        let mut batch = Vec::new();
        for table in self.every_table()? {
            if table.template.is_none() {
                batch.push(table_entry(&table.id, Some(&table.name)));
            }
            match self.row_writes(&table.id, None) {
                Ok(rows) => batch.extend(rows),
                Err(_) => complete = false,
            }
            let Ok((_, index)) = self.table_index(&table.id) else {
                complete = false;
                continue;
            };
            let mut pages = Vec::with_capacity(index.rows.len());
            for row in &index.rows {
                batch.extend(row.holder_entry(&table.id));
                pages.push((row.page_in(&table.id), row.written));
            }
            for (page, written) in pages {
                match self.comment_writes(&page, None) {
                    Ok(comments) => batch.extend(comments),
                    Err(_) => complete = false,
                }
                if written {
                    match self.page_text(&page) {
                        Ok(text) => batch.extend(text),
                        Err(_) => complete = false,
                    }
                    self.close_page(&page);
                }
                if batch.len() >= 512 {
                    track(&batch);
                    self.store.index(&batch, None)?;
                    batch.clear();
                }
            }
        }
        if complete {
            track(&batch);
            batch.extend(old.into_iter().map(|(found, id)| removed(found, &id)));
        }
        let indexed = self.store.index(&batch, complete.then_some(INDEX_VERSION));
        self.commented = None;
        indexed
    }

    pub(crate) fn text_blocks(&mut self, page: &PageId) -> Result<Vec<BlockId>, Error> {
        Ok(self
            .views(page, 0, usize::MAX)?
            .into_iter()
            .filter(|view| {
                matches!(
                    view.kind,
                    BlockKind::Section
                        | BlockKind::Code
                        | BlockKind::Math
                        | BlockKind::Media
                        | BlockKind::Conversation
                )
            })
            .map(|view| view.block)
            .collect())
    }

    pub(crate) fn unindexed_page(&mut self, page: &PageId) -> Result<Vec<IndexWrite>, Error> {
        let mut writes = Vec::new();
        for block in self.text_blocks(page)? {
            writes.extend(unindexed(&mut self.store, Found::Text, block.as_str())?);
            writes.push(removed(Found::Media, block.as_str()));
        }
        writes.push(removed(Found::Page, page.as_str()));
        writes.push(removed(Found::View, page.as_str()));
        Ok(writes)
    }

    pub(crate) fn view_entry(&mut self, page: &PageId) -> Result<IndexWrite, Error> {
        let mut tables: Vec<&str> = self
            .page(page)?
            .1
            .placed_views()
            .filter_map(|view| view.joined.as_ref())
            .flat_map(|joined| &joined.tables)
            .map(BlockId::as_str)
            .collect();
        tables.sort_unstable();
        tables.dedup();
        let text = tables.join(" ");
        Ok(IndexWrite {
            found: Found::View,
            id: page.to_string(),
            entry: (!text.is_empty()).then_some(IndexEntry {
                page: None,
                table: None,
                text,
            }),
        })
    }

    fn view_writes(&mut self, page: &PageId) -> Result<Option<IndexWrite>, Error> {
        let write = self.view_entry(page)?;
        let held = self.store.indexed(Found::View, page.as_str())?;
        let held = held.first().map(|(_, text)| text);
        let changed = held != write.entry.as_ref().map(|entry| &entry.text);
        Ok(changed.then_some(write))
    }

    fn every_page(&mut self) -> Result<Vec<PageId>, Error> {
        let mut pages = Vec::new();
        for area in self.all_areas()? {
            let document = Document::Area(area.id.clone());
            if let Ok(held) = self.visiting(document, |w| w.pages(&area.id)) {
                pages.extend(held.into_iter().map(|page| page.id));
            }
        }
        for table in self.every_table()? {
            let document = Document::Table(table.id.clone());
            if let Ok(held) = self.visiting(document, |w| w.written_row_pages(&table.id)) {
                pages.extend(held);
            }
        }
        Ok(pages)
    }

    pub(crate) fn joined_views(&mut self, table: &BlockId) -> Result<Vec<(PageId, ViewId)>, Error> {
        let complete = self.store.index_version()? >= INDEX_VERSION;
        let mut pages: Vec<PageId> = if complete {
            let hits = self.store.every_match(&[table.to_string()], Found::View)?;
            hits.iter().map(|hit| PageId::stored(&hit.id)).collect()
        } else {
            self.every_page()?
        };
        pages.sort_unstable();
        let mut found = Vec::new();
        for page in pages {
            let shown = Document::Page(page.clone());
            let views = match self.visiting(shown, |w| w.views(&page, 0, usize::MAX)) {
                Err(Error::NotFound) => continue,
                Err(_) if !complete => continue,
                views => views?,
            };
            let over = views.into_iter().filter(|view| view.joins(table));
            found.extend(over.map(|view| (page.clone(), view.id)));
        }
        Ok(found)
    }

    pub(crate) fn page_text(&mut self, page: &PageId) -> Result<Vec<IndexWrite>, Error> {
        let blocks = self.text_blocks(page)?;
        self.entries_on(page, &blocks, true)
    }

    fn held_by(&mut self, page: &PageId) -> Result<Option<BlockId>, Error> {
        let Some((first, _)) = holder(self.page_doc(page)?, page) else {
            return Ok(None);
        };
        let now = self.row_of(page)?.map(|(table, _)| table);
        Ok(Some(now.unwrap_or(first)))
    }

    fn entries_on(
        &mut self,
        page: &PageId,
        blocks: &[BlockId],
        anew: bool,
    ) -> Result<Vec<IndexWrite>, Error> {
        let table = self.held_by(page)?;
        let mut writes = Vec::new();
        for block in blocks {
            let doc = self.page_doc(page)?;
            let mut targets = BTreeSet::new();
            let section = model::section_object(doc, block.as_str())
                .map(|object| {
                    crate::section::plain(doc, &object, |mark| {
                        targets.extend(target(mark));
                    })
                })
                .transpose()?;
            let link = link_entry(block.as_str(), page, table.as_ref(), &targets);
            let held = self.store.indexed(Found::Link, block.as_str())?;
            if anew
                || held.first().map(|(_, text)| text)
                    != link.entry.as_ref().map(|entry| &entry.text)
            {
                writes.push(link);
            }
            if section.is_none() {
                writes.push(self.media_entry((page, table.as_ref()), block)?);
            }
            writes.extend(self.text_writes((page, table.as_ref()), block, section, anew)?);
        }
        writes.push(self.view_entry(page)?);
        Ok(writes)
    }

    pub(crate) fn block_entries(
        &mut self,
        blocks: impl IntoIterator<Item = (PageId, BlockId)>,
    ) -> Result<Vec<IndexWrite>, Error> {
        let mut pages: BTreeMap<PageId, Vec<BlockId>> = BTreeMap::new();
        for (page, block) in blocks {
            pages.entry(page).or_default().push(block);
        }
        let mut writes = Vec::new();
        for (page, blocks) in pages {
            if (self.page_lives(&page)? && !self.is_closed(&page)?)
                || self.shared_page_written(&page, None)? == Some(true)
            {
                writes.extend(self.entries_on(&page, &blocks, false)?);
            }
        }
        Ok(writes)
    }

    fn media_entry(
        &mut self,
        (page, table): (&PageId, Option<&BlockId>),
        block: &BlockId,
    ) -> Result<IndexWrite, Error> {
        let doc = self.page_doc(page)?;
        let media = model::media(doc, block.as_str());
        Ok(IndexWrite {
            found: Found::Media,
            id: block.to_string(),
            entry: media.map(|media| IndexEntry {
                page: Some(page.clone()),
                table: table.cloned(),
                text: media.name,
            }),
        })
    }

    pub(crate) fn row_writes(
        &mut self,
        table: &BlockId,
        only: Option<&[RowId]>,
    ) -> Result<Vec<IndexWrite>, Error> {
        let listed = self.table_template(table)?.is_none();
        let Some(database) = self.database(table)?.filter(|_| listed) else {
            return Ok(only
                .unwrap_or(&[])
                .iter()
                .map(|row| removed_row(table, row))
                .collect());
        };
        let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
        let (_, index) = self.table_index(table)?;
        let mut rows = database_query::search_rows(index, &live, only);
        self.finish_rows(&Permission::Owner, table, &mut rows)?;
        let mut writes: Vec<IndexWrite> = rows
            .iter()
            .map(|row| {
                let text = row_text(&database.fields, row);
                IndexWrite {
                    found: Found::Row,
                    id: row_key(table, &row.id),
                    entry: (!text.is_empty()).then_some(IndexEntry {
                        page: None,
                        table: None,
                        text,
                    }),
                }
            })
            .collect();
        if let Some(only) = only {
            let shown: HashSet<&RowId> = rows.iter().map(|row| &row.id).collect();
            writes.extend(
                only.iter()
                    .filter(|row| !shown.contains(row))
                    .map(|row| removed_row(table, row)),
            );
        }
        Ok(writes)
    }

    pub(crate) fn rows_anew(&mut self, table: &BlockId) -> Result<Vec<IndexWrite>, Error> {
        let mut writes = self.row_writes(table, None)?;
        let held = self.store.indexed(Found::Row, &format!("{table}/"))?;
        let held: HashMap<String, String> = held.into_iter().collect();
        writes.retain(|write| held.get(&write.id) != write.entry.as_ref().map(|entry| &entry.text));
        Ok(writes)
    }

    pub(crate) fn every_row_page(&mut self, table: &BlockId) -> Result<Vec<PageId>, Error> {
        let index = self.table_index(table)?.1;
        Ok(index.entries().map(|(row, _)| id_of(table, row)).collect())
    }

    pub fn written_row_pages(&mut self, table: &BlockId) -> Result<Vec<PageId>, Error> {
        let (_, index) = self.table_index(table)?;
        Ok(index.written_pages(table).collect())
    }

    pub(crate) fn removed_rows(&mut self, table: &BlockId) -> Result<Vec<IndexWrite>, Error> {
        let listed = self.table_template(table)?.is_none();
        let (_, index) = self.table_index(table)?;
        Ok(index
            .rows
            .iter()
            .flat_map(|row| {
                listed
                    .then(|| removed_row(table, &row.id))
                    .into_iter()
                    .chain(row.left_holder(table))
            })
            .collect())
    }

    pub(crate) fn link_dependents(&mut self, table: &BlockId) -> Result<Vec<BlockId>, Error> {
        let origins = match self.database_index(table) {
            Ok((_, index)) => index.origins(),
            Err(Error::NotFound) => Vec::new(),
            Err(error) => return Err(error),
        };
        self.linkers_from(table, origins)
    }

    pub(crate) fn row_linkers(
        &mut self,
        table: &BlockId,
        changed: &BTreeSet<RowId>,
    ) -> Result<Vec<BlockId>, Error> {
        let came = self.came_from(table, Some(changed))?;
        self.linkers_from(table, came.into_keys())
    }

    fn linkers_from(
        &mut self,
        table: &BlockId,
        origins: impl IntoIterator<Item = BlockId>,
    ) -> Result<Vec<BlockId>, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let mut linkers = crate::link_index::linkers(workspace, table);
        for origin in origins {
            linkers.extend(crate::link_index::linkers(workspace, &origin));
        }
        linkers.sort();
        linkers.dedup();
        Ok(linkers)
    }

    pub(crate) fn came_from(
        &mut self,
        table: &BlockId,
        rows: Option<&BTreeSet<RowId>>,
    ) -> Result<HashMap<BlockId, HashSet<RowId>>, Error> {
        let (doc, index) = match self.database_index(table) {
            Ok(found) => found,
            Err(Error::NotFound) => return Ok(HashMap::new()),
            Err(error) => return Err(error),
        };
        let kept: Vec<_> = match rows {
            Some(rows) => rows
                .iter()
                .filter_map(|row| crate::row_move::kept(doc, table, row))
                .collect(),
            None => index
                .rows
                .iter()
                .filter_map(|row| row.kept.clone())
                .collect(),
        };
        let mut came: HashMap<BlockId, HashSet<RowId>> = HashMap::new();
        for (table, row) in kept.into_iter().flat_map(|kept| kept.from) {
            came.entry(table).or_default().insert(row);
        }
        Ok(came)
    }

    pub(crate) fn linking_rows(
        &mut self,
        linker: &BlockId,
        target: &BlockId,
        changed: Option<&BTreeSet<RowId>>,
    ) -> Result<Vec<RowId>, Error> {
        let cells = self.linking_cells(linker, target, changed)?.into_iter();
        let mut rows: Vec<RowId> = cells.map(|(_, row)| row).collect();
        rows.dedup();
        Ok(rows)
    }

    pub(crate) fn linking_cells(
        &mut self,
        linker: &BlockId,
        target: &BlockId,
        changed: Option<&BTreeSet<RowId>>,
    ) -> Result<Vec<(FieldId, RowId)>, Error> {
        let Some(database) = self.database(linker)? else {
            return Ok(Vec::new());
        };
        let came = self.came_from(target, changed)?;
        let linked_by = |field: &crate::Field, id: &RowId| {
            field.link.as_ref() == Some(target) && changed.is_none_or(|rows| rows.contains(id))
                || field.link.as_ref().is_some_and(|table| {
                    let rows = came.get(table);
                    rows.is_some_and(|rows| rows.contains(id))
                })
        };
        let (_, index) = self.table_index(linker)?;
        let mut linking = Vec::new();
        for (row, cells) in index.entries() {
            for field in database.fields.iter() {
                if let Some(Cell::Links(linked)) = cells.get(field.id.as_str())
                    && linked.iter().any(|id| linked_by(field, id))
                {
                    linking.push((field.id.clone(), row.clone()));
                }
            }
        }
        Ok(linking)
    }

    fn text_writes(
        &mut self,
        (page, table): (&PageId, Option<&BlockId>),
        block: &BlockId,
        section: Option<String>,
        anew: bool,
    ) -> Result<Vec<IndexWrite>, Error> {
        let text = match section {
            Some(text) => Some(text),
            None => match self.code(page, block)? {
                Some(code) => Some(code.text),
                None => match self.math(page, block)? {
                    Some(math) => Some(math),
                    None => self
                        .conversation(page, block)?
                        .and_then(|conversation| conversation.thread)
                        .map(|thread| thread.title),
                },
            },
        };
        let kept: Vec<(String, String)> = text
            .map(|text| crate::search::section_chunks(&text))
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(number, chunk)| (format!("{block}#{number}"), chunk))
            .collect();
        let held = self.store.indexed(Found::Text, block.as_str())?;
        let mut writes: Vec<IndexWrite> = kept
            .iter()
            .filter(|(id, chunk)| anew || held.iter().all(|(row, text)| row != id || text != chunk))
            .map(|(id, chunk)| IndexWrite {
                found: Found::Text,
                id: id.clone(),
                entry: Some(IndexEntry {
                    page: Some(page.clone()),
                    table: table.cloned(),
                    text: chunk.clone(),
                }),
            })
            .collect();
        writes.extend(
            held.iter()
                .filter(|(row, _)| !kept.iter().any(|(id, _)| id == row))
                .map(|(row, _)| removed(Found::Text, row)),
        );
        Ok(writes)
    }

    pub(crate) fn leaving(&mut self, mutation: &Mutation) -> Option<(PageId, BlockId)> {
        let (Mutation::RemoveView { page, view } | Mutation::JoinSection { page, view }) = mutation
        else {
            return None;
        };
        let block = self.page(page).ok()?.1.view(view)?.block.clone();
        Some((page.clone(), block))
    }

    pub(crate) fn index_writes(
        &mut self,
        mutation: &Mutation,
        written: &Written,
        leaving: Option<(PageId, BlockId)>,
    ) -> Result<Vec<IndexWrite>, Error> {
        let mut writes = written.index.clone();
        let mut blocks: Vec<(PageId, BlockId)> = leaving.into_iter().collect();
        let mut tables: Vec<BlockId> = Vec::new();
        let mut whole: BTreeSet<BlockId> = BTreeSet::new();
        let mut named: Vec<(BlockId, RowId)> = Vec::new();
        let mut cells: Vec<(BlockId, RowId, FieldId)> = Vec::new();
        let mut rows: Vec<(BlockId, RowId)> = Vec::new();
        match (mutation, &written.created) {
            (Mutation::CreatePage { title, .. }, Some(Created::Page(page))) => {
                writes.push(page_entry(page, title));
            }
            (Mutation::RenamePage { page, title }, _) => writes.push(page_entry(page, title)),
            (Mutation::ImportMarkdown { area, .. }, _) => {
                let touched: HashSet<&Document> = written.touched.iter().collect();
                for entry in self.pages(area)? {
                    if touched.contains(&Document::Page(entry.id.clone())) {
                        writes.push(page_entry(&entry.id, &entry.title));
                    }
                }
                whole.extend(changed_tables(written));
            }
            (Mutation::EditPage { .. }, _) => whole.extend(changed_tables(written)),
            (Mutation::AddSource { name, .. }, Some(Created::Source(source)))
            | (Mutation::RenameSource { source, name }, _) => {
                writes.push(crate::source::source_entry(source, Some(name)));
            }
            (Mutation::AddRepositories { .. }, Some(Created::Sources(sources))) => {
                for source in sources {
                    writes.push(self.source_index(source));
                }
            }
            (
                Mutation::ChangeRepository { source, .. }
                | Mutation::FollowRepositoryRename { source, .. }
                | Mutation::AddSourceTab { source, .. }
                | Mutation::UpdateSourceTab { source, .. }
                | Mutation::MoveSourceTab { source, .. }
                | Mutation::RemoveSourceTab { source, .. },
                _,
            ) => writes.push(self.source_index(source)),
            (
                Mutation::AddSection { page, .. }
                | Mutation::BreakSection { page, .. }
                | Mutation::TurnIntoCode { page, .. }
                | Mutation::TurnIntoMath { page, .. }
                | Mutation::TurnIntoText { page, .. }
                | Mutation::AddMediaBlock { page, .. }
                | Mutation::AddConversationBlock { page, .. },
                Some(Created::Block { block, .. }),
            ) => {
                if changed_tables(written).next().is_some() {
                    blocks.extend(
                        self.text_blocks(page)?
                            .into_iter()
                            .map(|id| (page.clone(), id)),
                    );
                } else {
                    blocks.push((page.clone(), block.clone()));
                }
            }
            (Mutation::CreateTable { .. }, Some(Created::Table(table))) => {
                tables.push(table.clone());
            }
            (
                Mutation::AddDatabaseBlock { .. }
                | Mutation::AddTableBlock { .. }
                | Mutation::PasteTable { .. }
                | Mutation::DuplicateTable { .. },
                Some(Created::Block { block: table, .. }),
            ) => {
                tables.push(table.clone());
                whole.insert(table.clone());
            }
            (
                Mutation::AddRow {
                    block, cells: set, ..
                }
                | Mutation::AddViewRow {
                    block, cells: set, ..
                },
                Some(Created::Row(row)),
            ) => {
                rows.push((block.clone(), row.clone()));
                cells.extend(
                    set.iter()
                        .map(|(field, _)| (block.clone(), row.clone(), field.clone())),
                );
            }
            (Mutation::AddRows { block, rows: added }, Some(Created::Rows(made))) => {
                for (row, set) in made.iter().zip(added) {
                    rows.push((block.clone(), row.clone()));
                    cells.extend(
                        set.iter()
                            .map(|(field, _)| (block.clone(), row.clone(), field.clone())),
                    );
                }
            }
            (Mutation::SetRows { block, sets, .. }, _) => {
                for (rows, set) in sets {
                    cells.extend(rows.iter().flat_map(|row| {
                        set.iter()
                            .map(|(field, _)| (block.clone(), row.clone(), field.clone()))
                    }));
                }
            }
            (Mutation::RemoveRows { block, rows: gone }, _) => {
                for row in gone {
                    rows.push((block.clone(), row.clone()));
                    named.push((block.clone(), row.clone()));
                }
            }
            (
                Mutation::SetCells {
                    block,
                    row,
                    cells: set,
                },
                _,
            ) => {
                cells.extend(
                    set.iter()
                        .map(|(field, _)| (block.clone(), row.clone(), field.clone())),
                );
            }
            (
                Mutation::ChangeTables { tables: changes }
                | Mutation::ImportTables {
                    tables: changes, ..
                },
                _,
            ) => {
                for change in changes {
                    let table = &change.table;
                    if change.fields.iter().any(|field| !field.added) {
                        whole.insert(table.clone());
                    }
                    for row in &change.rows {
                        rows.push((table.clone(), row.row.clone()));
                        let set = row.cells.iter();
                        cells.extend(
                            set.map(|(field, _)| (table.clone(), row.row.clone(), field.clone())),
                        );
                    }
                    for row in &change.removed {
                        rows.push((table.clone(), row.clone()));
                        named.push((table.clone(), row.clone()));
                    }
                }
            }
            (
                Mutation::ChangeValues {
                    block,
                    row,
                    cells: set,
                    values,
                },
                _,
            ) => {
                let fields = set.iter().map(|(field, _)| field);
                let fields = fields.chain(values.iter().map(|change| &change.field));
                cells.extend(fields.map(|field| (block.clone(), row.clone(), field.clone())));
            }
            (
                Mutation::SetCell {
                    block, row, field, ..
                }
                | Mutation::SetFirstCell {
                    block, row, field, ..
                },
                _,
            ) => cells.push((block.clone(), row.clone(), field.clone())),
            (
                Mutation::MoveRow { block, row, .. } | Mutation::MoveViewRow { block, row, .. },
                _,
            ) => {
                let fields = mutation.regrouped().into_iter();
                cells.extend(fields.map(|(field, ..)| (block.clone(), row.clone(), field.clone())));
            }
            (
                Mutation::MoveRows {
                    from,
                    rows: left,
                    to,
                    ..
                },
                Some(Created::Rows(made)),
            ) => {
                rows.extend(made.iter().map(|row| (to.clone(), row.clone())));
                rows.extend(left.iter().map(|row| (from.clone(), row.clone())));
                named.extend(left.iter().map(|row| (from.clone(), row.clone())));
                named.extend(made.iter().map(|row| (to.clone(), row.clone())));
            }
            (
                Mutation::RemoveRow { block, row } | Mutation::SetOutsideRow { block, row, .. },
                _,
            ) => {
                rows.push((block.clone(), row.clone()));
                named.push((block.clone(), row.clone()));
            }
            (
                Mutation::RenameField { block, .. }
                | Mutation::RemoveField { block, .. }
                | Mutation::SetFieldKind { block, .. }
                | Mutation::SetFieldAddress { block, .. }
                | Mutation::SetFieldSeveral { block, .. }
                | Mutation::SetOption { block, .. }
                | Mutation::RemoveOption { block, .. }
                | Mutation::SetFieldLink { block, .. },
                _,
            ) => {
                whole.insert(block.clone());
            }
            (Mutation::AddComment { page, .. }, Some(Created::Comment(comment)))
            | (
                Mutation::EditComment { page, comment, .. }
                | Mutation::ResolveComment { page, comment, .. }
                | Mutation::DeleteComment { page, comment },
                _,
            ) => writes.extend(self.comment_writes(page, Some(comment))?),
            _ => {}
        }
        let mut names: HashMap<BlockId, Option<FieldId>> = HashMap::new();
        for (table, row, field) in cells {
            if !names.contains_key(&table) {
                names.insert(table.clone(), self.first_field(&table)?);
            }
            if names[&table].as_ref() == Some(&field) {
                named.push((table.clone(), row.clone()));
            }
            rows.push((table, row));
        }
        let mut dependents = Vec::new();
        for table in &whole {
            dependents.extend(self.link_dependents(table)?);
        }
        whole.extend(dependents);
        let mut renamed: BTreeMap<BlockId, BTreeSet<RowId>> = BTreeMap::new();
        for (table, row) in named {
            renamed.entry(table).or_default().insert(row);
        }
        for (table, changed) in &renamed {
            for linker in self.row_linkers(table, changed)? {
                if whole.contains(&linker) {
                    continue;
                }
                let linking = self.linking_rows(&linker, table, Some(changed))?;
                rows.extend(linking.into_iter().map(|row| (linker.clone(), row)));
            }
        }
        let mut by_table: BTreeMap<BlockId, BTreeSet<RowId>> = BTreeMap::new();
        for (table, row) in rows {
            if !whole.contains(&table) {
                by_table.entry(table).or_default().insert(row);
            }
        }
        for table in &whole {
            writes.extend(self.row_writes(table, None)?);
        }
        for (table, ids) in by_table {
            let ids: Vec<RowId> = ids.into_iter().collect();
            writes.extend(self.row_writes(&table, Some(&ids))?);
        }
        writes.extend(self.rows_left(&written.index)?);
        self.shared_pages(&mut writes)?;
        let mut pages: Vec<PageId> = Vec::new();
        for changed in &written.changed {
            match changed {
                Changed::Block(page, block) => blocks.push((page.clone(), block.clone())),
                Changed::Table(table) => tables.push(table.clone()),
                Changed::Views(page) => pages.push(page.clone()),
                _ => {}
            }
        }
        pages.extend(
            written
                .new
                .iter()
                .filter_map(|(document, _)| match document {
                    Document::Page(page) => Some(page.clone()),
                    _ => None,
                }),
        );
        pages.sort();
        pages.dedup();
        for page in pages {
            writes.extend(self.view_writes(&page)?);
        }
        blocks.sort();
        blocks.dedup();
        tables.sort();
        tables.dedup();
        writes.extend(self.block_entries(blocks)?);
        for table in tables {
            let listed = self.table_template(&table)?.is_none();
            let name = self.table_name(&table)?.filter(|_| listed);
            writes.push(table_entry(&table, name.as_deref()));
        }
        Ok(writes)
    }

    pub(crate) fn shared_pages(&mut self, writes: &mut Vec<IndexWrite>) -> Result<(), Error> {
        if !writes
            .iter()
            .any(|write| matches!(write.found, Found::Row | Found::Holder) && write.entry.is_none())
        {
            return Ok(());
        }
        let mut left = HashSet::new();
        let mut added = HashMap::<PageId, Vec<(String, String)>>::new();
        for write in writes.iter() {
            match (write.found, &write.entry) {
                (Found::Page, None) => {
                    left.insert(PageId::stored(&write.id));
                }
                (Found::Comment, None) => {
                    if let Some(id) = self.commented()?.comment_at(&write.id)
                        && let Some(page) = self.page_of_comment(&id)?
                    {
                        left.insert(page);
                    }
                }
                (Found::Holder, Some(entry)) => {
                    if let Some(page) = &entry.page {
                        added
                            .entry(page.clone())
                            .or_default()
                            .push((write.id.clone(), entry.text.clone()));
                    }
                }
                _ => {}
            }
        }
        for page in left {
            if let Some(written) = self.shared_page_written(&page, added.remove(&page))? {
                if written {
                    writes.extend(self.page_text(&page)?);
                }
                writes.extend(self.comment_writes(&page, None)?);
            }
        }
        Ok(())
    }

    pub(crate) fn shared_page_written(
        &mut self,
        page: &PageId,
        added: Option<Vec<(String, String)>>,
    ) -> Result<Option<bool>, Error> {
        let prefix = format!("{page}/");
        let mut held = self.store.indexed(Found::Holder, &prefix)?;
        held.extend(added.into_iter().flatten());
        let mut written = None;
        for (id, origin) in &held {
            let Some(current) = id.strip_prefix(&prefix) else {
                continue;
            };
            for key in [current, origin] {
                let Some((table, row)) = key.split_once('/') else {
                    continue;
                };
                let table = BlockId::stored(table);
                if self.table_name(&table)?.is_some()
                    && let Some(row) = self.table_index(&table)?.1.at(&RowId::stored(row))
                    && row.page_in(&table) == *page
                {
                    if row.written {
                        return Ok(Some(true));
                    }
                    written = Some(false);
                }
            }
        }
        Ok(written)
    }

    pub(crate) fn rows_left(&mut self, writes: &[IndexWrite]) -> Result<Vec<IndexWrite>, Error> {
        let gone = |write: &&IndexWrite| write.found == Found::Table && write.entry.is_none();
        let mut left: BTreeMap<BlockId, BTreeSet<RowId>> = BTreeMap::new();
        for table in writes.iter().filter(gone) {
            let table = BlockId::stored(&table.id);
            for linker in self.link_dependents(&table)? {
                let linking = self.linking_rows(&linker, &table, None)?;
                left.entry(linker).or_default().extend(linking);
            }
        }
        let mut anew = Vec::new();
        for (table, rows) in left {
            let rows: Vec<RowId> = rows.into_iter().collect();
            anew.extend(self.row_writes(&table, Some(&rows))?);
        }
        Ok(anew)
    }

    pub(crate) fn first_field(&mut self, table: &BlockId) -> Result<Option<FieldId>, Error> {
        Ok(self
            .database(table)?
            .and_then(|database| database.title().map(|field| field.id.clone())))
    }
}
