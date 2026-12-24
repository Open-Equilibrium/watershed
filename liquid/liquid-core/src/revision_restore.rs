use std::collections::{HashMap, HashSet};

use automerge::{AutoCommit, ChangeHash, ObjId, ROOT, ReadDoc, Value};

use crate::app::OWNING_APP;
use crate::connection::{self, Connection};
use crate::database::Waiting;
use crate::entry_map;
use crate::joined;
use crate::model;
use crate::order::Order;
use crate::revision::{HISTORY_BATCH, Parts, SAVE_POINT_GAP_MS, Version};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Actor, Applied, BlockId, BlockKind, Cell, Document, Error, FieldId,
    MemoryStore, Mutation, Operation, Origin, PageId, Permission, Purge, Request, RowId, database,
    inverse, root_map, section,
};

fn all_gone(
    doc: &AutoCommit,
    view: &ObjId,
    at: &[ChangeHash],
    tables: &HashSet<String>,
) -> Option<bool> {
    let mut known = joined::tables_at(doc, view, at).peekable();
    known.peek()?;
    Some(known.all(|table| tables.contains(&table)))
}

fn views_of(doc: &AutoCommit, at: &[ChangeHash], tables: &HashSet<String>) -> Vec<String> {
    let Ok(Some((Value::Object(_), views))) = doc.get_at(&ROOT, model::VIEWS, at) else {
        return Vec::new();
    };
    doc.map_range_at(&views, .., at)
        .filter(|item| {
            if let Some(gone) = all_gone(doc, &item.id(), at, tables) {
                return gone;
            }
            matches!(
                doc.get_at(item.id(), model::TABLE, at),
                Ok(Some((Value::Scalar(table), _))) if table.as_str().is_some_and(|table| tables.contains(table))
            )
        })
        .map(|item| item.key.to_string())
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowVersion {
    pub text: bool,
    pub fields: bool,
}

type RowThen = (BlockId, RowId, Vec<(FieldId, Cell)>);

fn hide(doc: &mut AutoCommit, views: &[String]) -> Result<(), Error> {
    for view in views {
        if let Some(shown) = model::live(doc, model::VIEWS, view) {
            model::mark_deleted(doc, &shown)?;
        }
    }
    Ok(())
}

impl<S: Store> Workspace<S> {
    fn deleted_tables(&mut self) -> Result<HashSet<String>, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let Some(map) = model::child(workspace, &ROOT, model::TABLES) else {
            return Ok(HashSet::new());
        };
        Ok(workspace
            .map_range(&map, ..)
            .map(|item| item.key.to_string())
            .filter(|key| model::live_in(workspace, &map, key).is_none())
            .collect())
    }

    pub(crate) fn page_documents_at(
        &mut self,
        page: &PageId,
        to: &Action,
    ) -> Result<Vec<Document>, Error> {
        let mut documents = self.page_documents(page)?;
        let shown = Document::Page(page.clone());
        let heads = self
            .heads_at(&documents, to)?
            .into_iter()
            .find_map(|(document, heads)| (document == shown).then_some(heads));
        let doc = self.doc(&shown)?;
        let Some(heads) = heads.filter(|heads| model::has_all(doc, heads)) else {
            return Ok(documents);
        };
        let then = doc.fork_at(&heads)?;
        for view in Order::read(&then).window(0, usize::MAX) {
            for table in self.view_tables(&view)? {
                let table = Document::Table(table);
                if !documents.contains(&table) {
                    documents.push(table);
                }
            }
        }
        Ok(documents)
    }

    fn joined_tables_at(
        &mut self,
        page: &PageId,
        heads: Option<&Vec<ChangeHash>>,
    ) -> Result<Vec<BlockId>, Error> {
        let doc = self.doc(&Document::Page(page.clone()))?;
        let Some(heads) = heads.filter(|heads| model::has_all(doc, heads)) else {
            return Ok(Vec::new());
        };
        let then = doc.fork_at(heads)?;
        Ok(Order::read(&then)
            .placed_views()
            .filter(|view| view.joined.is_some())
            .flat_map(|view| view.tables().to_vec())
            .collect())
    }

    fn present(&mut self, action: &Action, documents: &[Document]) -> bool {
        action.changes.iter().all(|(document, hash)| {
            !documents.contains(document)
                || self
                    .doc(document)
                    .ok()
                    .and_then(|doc| doc.get_change_meta_by_hash(hash).map(|_| ()))
                    .is_some()
        })
    }

    pub fn versions(&mut self, page: &PageId) -> Result<Vec<Version>, Error> {
        let (documents, own) = self.page_history(page)?;
        let shown = Document::Page(page.clone());
        let mut versions = Vec::new();
        let mut newer: Option<Action> = None;
        let mut before: Option<ActionId> = None;
        'pages: loop {
            let listed = self
                .store
                .history_of(&documents, before.as_ref(), HISTORY_BATCH)?;
            let Some(last) = listed.last() else {
                break;
            };
            before = Some(last.id.clone());
            for action in listed {
                if !self.present(&action, std::slice::from_ref(&shown)) {
                    break 'pages;
                }
                if let Some(own) = &own
                    && !self.concerns_row_page(&action, own)?
                {
                    continue;
                }
                let gap = newer
                    .as_ref()
                    .is_some_and(|newer| newer.at - action.at >= SAVE_POINT_GAP_MS);
                let boundary = newer
                    .as_ref()
                    .is_none_or(|newer| gap || newer.actor != action.actor);
                if boundary {
                    versions.push(Version {
                        after: action.id.clone(),
                        at: action.at,
                        actor: action.actor.clone(),
                        save_point: gap,
                    });
                }
                let stops = matches!(
                    &action.operation,
                    Operation::Purge { target: Purge::Page(purged) } if purged == page
                );
                newer = Some(action);
                if stops {
                    break 'pages;
                }
            }
        }
        Ok(versions)
    }

    pub(crate) fn target(&mut self, to: &ActionId) -> Result<Action, Error> {
        let found = self.actions(std::slice::from_ref(to))?.pop();
        found
            .filter(|action| !action.changes.is_empty())
            .ok_or(Error::NotFound)
    }

    pub(crate) fn heads_at(
        &mut self,
        documents: &[Document],
        to: &Action,
    ) -> Result<Vec<(Document, Vec<ChangeHash>)>, Error> {
        let mut found: HashMap<Document, Vec<ChangeHash>> = HashMap::new();
        let mut older = vec![to.clone()];
        while let Some(last) = older.last() {
            let before = last.id.clone();
            for action in older {
                for document in documents {
                    if found.contains_key(document) {
                        continue;
                    }
                    let heads = action
                        .heads
                        .iter()
                        .find(|(kept, _)| kept == document)
                        .map(|(_, heads)| heads.clone())
                        .or_else(|| {
                            action
                                .changes
                                .iter()
                                .find(|(kept, _)| kept == document)
                                .map(|(_, hash)| vec![*hash])
                        });
                    if let Some(heads) = heads {
                        found.insert(document.clone(), heads);
                    }
                }
            }
            if found.len() == documents.len() {
                break;
            }
            older = self
                .store
                .history_of(documents, Some(&before), HISTORY_BATCH)?;
        }
        for document in documents {
            if let Document::Page(page) = document
                && !found.contains_key(document)
            {
                match self.row_then(page, to) {
                    Ok(Some(_)) => {
                        let mut begun = self.unwritten_row_page(page)?;
                        found.insert(document.clone(), begun.doc.get_heads());
                    }
                    Ok(None) | Err(Error::Purged) => {}
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(documents
            .iter()
            .filter_map(|document| Some((document.clone(), found.remove(document)?)))
            .collect())
    }

    fn row_then(&mut self, page: &PageId, to: &Action) -> Result<Option<AutoCommit>, Error> {
        let Some((table, row)) = self.row_of(page)? else {
            return Ok(None);
        };
        let document = Document::Table(table.clone());
        let heads = self.heads_at(std::slice::from_ref(&document), to)?;
        let Some((_, heads)) = heads.into_iter().next() else {
            return Ok(None);
        };
        let doc = self.doc(&document)?;
        if !model::has_all(doc, &heads) {
            return Err(Error::Purged);
        }
        let then = doc.fork_at(&heads)?;
        Ok(database::row_exists(&then, &table, &row)
            .is_ok()
            .then_some(then))
    }

    fn row_at(&mut self, page: &PageId, to: &ActionId) -> Result<RowThen, Error> {
        let (table, row) = self.row_of(page)?.ok_or(Error::NotFound)?;
        let target = self.target(to)?;
        let then = self.row_then(page, &target)?.ok_or(Error::NotFound)?;
        let now = self
            .table_index(&table)?
            .1
            .cells(&row)
            .cloned()
            .ok_or(Error::NotFound)?;
        let doc = self.table_doc(&table)?;
        let fields = database::read(doc, &table)?.map_or_else(Vec::new, |read| read.fields);
        let mut changed = Vec::new();
        for field in fields {
            let before = database::any_cell(&then, &table, &row, &field).unwrap_or(Cell::Empty);
            let held = now.get(field.id.as_str()).map_or(0, crate::values::count);
            if now.get(field.id.as_str()).unwrap_or(&Cell::Empty) == &before
                || database::check_cell(self.table_doc(&table)?, &table, &field.id, &before, held)
                    .is_err()
            {
                continue;
            }
            match self.held_cell(&table, &field.id, &before) {
                Ok(_) => changed.push((field.id, before)),
                Err(Error::NotFound | Error::WrongKind) => {}
                Err(error) => return Err(error),
            }
        }
        Ok((table, row, changed))
    }

    pub fn row_version(&mut self, page: &PageId, to: &ActionId) -> Result<RowVersion, Error> {
        self.readable_after(std::slice::from_ref(to))?;
        let fields = match self.row_at(page, to) {
            Ok((_, _, fields)) => fields,
            Err(Error::NotFound | Error::Purged) => Vec::new(),
            Err(error) => return Err(error),
        };
        let mut text = false;
        let action = self.target(to)?;
        for (document, target) in self.heads_at(&[Document::Page(page.clone())], &action)? {
            let doc = self.doc(&document)?;
            let current = root_map::heads(doc);
            text = !model::has_all(doc, &target) || !doc.diff(&current, &target).is_empty();
        }
        Ok(RowVersion {
            text,
            fields: !fields.is_empty(),
        })
    }

    pub fn restore_fields(
        &mut self,
        actor: &Actor,
        page: &PageId,
        to: &ActionId,
    ) -> Result<Applied, Error> {
        self.permit(actor)?;
        self.readable_after(std::slice::from_ref(to))?;
        let (block, row, cells) = self.row_at(page, to)?;
        if cells.is_empty() {
            return Err(Error::NoChange);
        }
        self.apply(Request {
            actor: actor.clone(),
            origin: Origin::Ui,
            mutation: Mutation::SetCells { block, row, cells },
        })
    }

    pub fn restore(
        &mut self,
        actor: &Actor,
        page: &PageId,
        to: &ActionId,
    ) -> Result<Applied, Error> {
        self.permit(actor)?;
        let restored = self.restoring(actor, page, to);
        if restored.is_err() {
            self.rollback();
        }
        restored
    }

    fn restoring(&mut self, actor: &Actor, page: &PageId, to: &ActionId) -> Result<Applied, Error> {
        self.readable_after(std::slice::from_ref(to))?;
        let action = self.target(to)?;
        let shown = Document::Page(page.clone());
        let documents = if self.row_of(page)?.is_some() {
            vec![shown.clone()]
        } else {
            self.page_documents_at(page, &action)?
        };
        let heads = self.heads_at(&documents, &action)?;
        if !heads.iter().any(|(document, _)| *document == shown) {
            return Err(Error::NotFound);
        }
        let mut targets = Vec::new();
        for (document, target) in heads {
            let doc = self.doc(&document)?;
            if model::has_all(doc, &target) {
                targets.push((document, target));
            } else if document == shown {
                return Err(Error::Purged);
            }
        }
        let deleted = self.deleted_tables()?;
        let shown: Vec<Document> = targets
            .iter()
            .map(|(document, _)| document.clone())
            .collect();
        let before = self.indexed(&shown, &Parts::new())?;
        let rows = self.rows_of(&shown, &Parts::new())?;
        let heads = self.joined_heads(page)?;
        let mut touched = Vec::new();
        let mut copied = Vec::new();
        for (document, target) in targets {
            let doc = self.doc(&document)?;
            if root_map::heads(doc) == target {
                continue;
            }
            let hidden = match document {
                Document::Page(_) => views_of(doc, &target, &deleted),
                _ => Vec::new(),
            };
            let waiting = match &document {
                Document::Table(table) => Some((table, Waiting::of(doc, table, None)?)),
                _ => None,
            };
            copied.extend(inverse::restore(doc, &document, target)?);
            if let Some((table, waiting)) = waiting {
                waiting.drop_others(doc, table, None)?;
            }
            hide(doc, &hidden)?;
            touched.push(document);
        }
        if touched.is_empty() {
            return Err(Error::NoChange);
        }
        let mut workspace_changed = false;
        let mut pages = Vec::new();
        let mut registered = Vec::new();
        let tables: Vec<BlockId> = self
            .every_table()?
            .into_iter()
            .map(|table| table.id)
            .collect();
        for document in &touched {
            match document {
                Document::Page(page) => {
                    let doc = self.doc(document)?;
                    section::migrate_page(doc)?;
                    crate::workspace_table::adopt_views(doc, &tables)?;
                    entry_map::complete(doc)?;
                    pages.push(page.clone());
                }
                Document::Table(table) => {
                    self.relink_table(table)?;
                    workspace_changed = true;
                }
                _ => {}
            }
        }
        for page in &pages {
            workspace_changed |= !self.register_page_apps(page)?.touched.is_empty();
            registered.extend(self.register_joined(page, &heads)?);
        }
        touched.extend(registered);
        let revived = self.revive_app_tables(&pages)?;
        for table in &revived {
            self.relink_table(table)?;
            touched.push(Document::Table(table.clone()));
        }
        workspace_changed |= !revived.is_empty();
        if workspace_changed {
            touched.push(Document::Workspace);
        }
        touched.extend(self.remark_row_pages(&touched.clone(), &rows, &mut Parts::new())?);
        let connections = self.restored_connections(&touched)?;
        let (linked, mut linked_changes) = connection::connect(self, connections)?;
        touched.extend(linked);
        linked_changes.extend(self.refresh_section_values(&mut touched, None)?);
        touched.sort_by_key(Document::key);
        touched.dedup();
        if !self.written(&touched) {
            return Err(Error::NoChange);
        }
        let id = ActionId::new()?;
        let action = Action {
            id: id.clone(),
            actor: actor.clone(),
            origin: Origin::Ui,
            permission: Permission::Owner,
            operation: Operation::Restore {
                page: page.clone(),
                to: to.clone(),
                copied,
            },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            approver: None,
            quiet: false,
        };
        let (mut changed, index) = self.reindex(&touched, before, &Parts::new())?;
        changed.append(&mut linked_changes);
        self.record(action, &touched, Vec::new(), index, &mut changed)?;
        Ok(Applied {
            action: id,
            created: None,
            changed,
            ran: Vec::new(),
            left: crate::Left::default(),
        })
    }

    fn revive_app_tables(&mut self, pages: &[PageId]) -> Result<Vec<BlockId>, Error> {
        let mut apps = Vec::new();
        for page in pages {
            for view in Order::read(self.doc(&Document::Page(page.clone()))?).window(0, usize::MAX)
            {
                if view.kind == BlockKind::App {
                    apps.push(view.block);
                }
            }
        }
        let doc = self.doc(&Document::Workspace)?;
        let Some(map) = model::child(doc, &ROOT, model::TABLES) else {
            return Ok(Vec::new());
        };
        let keys: Vec<String> = doc
            .map_range(&map, ..)
            .map(|item| item.key.to_string())
            .collect();
        let mut revived = Vec::new();
        for key in keys {
            let Some(entry) = model::child(doc, &map, &key) else {
                continue;
            };
            let owner = model::string(doc, &entry, OWNING_APP);
            if model::deleted(doc, &entry)
                && owner.is_some_and(|app| apps.iter().any(|known| known.as_str() == app))
            {
                model::revive(doc, &entry)?;
                revived.push(BlockId::stored(&key));
            }
        }
        Ok(revived)
    }

    fn restored_connections(&mut self, documents: &[Document]) -> Result<Vec<Connection>, Error> {
        let mut found = Vec::new();
        for document in documents {
            match document {
                Document::Page(page) => {
                    let doc = self.doc(document)?;
                    for view in Order::read(doc).window(0, usize::MAX) {
                        found.extend(connection::of_block(doc, page, &view.block));
                    }
                }
                Document::Table(table) => {
                    let doc = self.doc(document)?;
                    let fields =
                        database::read(doc, table)?.map_or_else(Vec::new, |read| read.fields);
                    found.extend(connection::of_table(table, &fields));
                }
                _ => {}
            }
        }
        Ok(found)
    }

    pub fn preview(
        &mut self,
        page: &PageId,
        to: &ActionId,
    ) -> Result<Workspace<MemoryStore>, Error> {
        Workspace::open(MemoryStore::holding(self.version_documents(page, to)?))
    }

    pub fn version_documents(
        &mut self,
        page: &PageId,
        to: &ActionId,
    ) -> Result<Vec<(Document, Vec<u8>)>, Error> {
        let mut documents = vec![Document::Workspace];
        for area in self.all_areas()? {
            for source in self.sources(&area.id)? {
                documents.push(Document::Source(source.id));
            }
            documents.push(Document::Area(area.id));
        }
        let own = self.row_of(page)?.map(|(table, _)| Document::Table(table));
        let action = self.target(to)?;
        documents.extend(self.page_documents_at(page, &action)?);
        documents.extend(own.filter(|own| !documents.contains(own)));
        let mut targets: HashMap<Document, Vec<ChangeHash>> =
            self.heads_at(&documents, &action)?.into_iter().collect();
        for table in self.joined_tables_at(page, targets.get(&Document::Page(page.clone())))? {
            let table = Document::Table(table);
            if !documents.contains(&table) {
                documents.push(table);
            }
        }
        let deleted = self.deleted_tables()?;
        let mut saved: Vec<(Document, Vec<u8>)> = Vec::new();
        loop {
            let mut linked = Vec::new();
            for document in documents {
                let Ok(doc) = self.doc(&document) else {
                    continue;
                };
                let mut then = match targets.get(&document) {
                    Some(heads) if model::has_all(doc, heads) => doc.fork_at(heads)?,
                    Some(_) if matches!(document, Document::Page(_)) => return Err(Error::Purged),
                    _ => doc.fork(),
                };
                match &document {
                    Document::Page(_) => {
                        let at = then.get_heads();
                        let hidden = views_of(&then, &at, &deleted);
                        hide(&mut then, &hidden)?;
                    }
                    Document::Table(table) => {
                        let targets = database::link_targets(&then, table);
                        linked.extend(targets.into_iter().flatten());
                    }
                    _ => {}
                }
                saved.push((document, then.save()));
            }
            documents = Vec::new();
            for table in linked.into_iter().map(Document::Table) {
                if !documents.contains(&table) && saved.iter().all(|(known, _)| *known != table) {
                    documents.push(table);
                }
            }
            if documents.is_empty() {
                return Ok(saved);
            }
            targets = self.heads_at(&documents, &action)?.into_iter().collect();
        }
    }
}
