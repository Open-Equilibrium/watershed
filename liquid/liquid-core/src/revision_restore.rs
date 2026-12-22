use std::collections::{HashMap, HashSet};

use automerge::{AutoCommit, ChangeHash, ObjId, Patch, ROOT, ReadDoc, Value};

use crate::app::OWNING_APP;
use crate::connection::{self, Connection};
use crate::inverse::Made;
use crate::model;
use crate::order::Order;
use crate::revision::{HISTORY_BATCH, Parts, SAVE_POINT_GAP_MS, Version};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Actor, Applied, BlockId, BlockKind, Document, Error, MemoryStore, Operation,
    Origin, PageId, Permission, Purge, database, patch, section,
};

fn deleted_views(doc: &AutoCommit, at: &[ChangeHash], tables: &HashSet<String>) -> HashSet<ObjId> {
    let Ok(Some((Value::Object(_), views))) = doc.get_at(&ROOT, model::VIEWS, at) else {
        return HashSet::new();
    };
    doc.map_range_at(&views, .., at)
        .filter(|item| {
            matches!(
                doc.get_at(item.id(), model::TABLE, at),
                Ok(Some((Value::Scalar(table), _))) if table.as_str().is_some_and(|table| tables.contains(table))
            )
        })
        .map(|item| item.id())
        .collect()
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
        to: &ActionId,
    ) -> Result<Vec<Document>, Error> {
        let mut documents = self.page_documents(page)?;
        let mut reaching = documents.clone();
        for action in self.actions(std::slice::from_ref(to))? {
            for (document, _) in action.changes {
                if !reaching.contains(&document) {
                    reaching.push(document);
                }
            }
        }
        let shown = Document::Page(page.clone());
        let heads = self
            .heads_at(&reaching, to)?
            .into_iter()
            .find_map(|(document, heads)| (document == shown).then_some(heads));
        let doc = self.doc(&shown)?;
        let Some(heads) = heads.filter(|heads| model::has_all(doc, heads)) else {
            return Ok(documents);
        };
        let then = doc.fork_at(&heads)?;
        for view in Order::read(&then).window(0, usize::MAX) {
            for table in self.view_tables(view.kind, &view.block)? {
                let table = Document::Table(table);
                if !documents.contains(&table) {
                    documents.push(table);
                }
            }
        }
        Ok(documents)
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
        let documents = self.page_documents(page)?;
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

    pub(crate) fn heads_at(
        &mut self,
        documents: &[Document],
        to: &ActionId,
    ) -> Result<Vec<(Document, Vec<ChangeHash>)>, Error> {
        let mut found: HashMap<Document, Vec<ChangeHash>> = HashMap::new();
        let mut reached = false;
        let mut before: Option<ActionId> = None;
        while found.len() < documents.len() {
            let page = self
                .store
                .history_of(documents, before.as_ref(), HISTORY_BATCH)?;
            let Some(last) = page.last() else {
                break;
            };
            before = Some(last.id.clone());
            for action in page {
                reached = reached || action.id == *to;
                if !reached {
                    continue;
                }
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
        }
        if !reached {
            return Err(Error::NotFound);
        }
        Ok(documents
            .iter()
            .filter_map(|document| Some((document.clone(), found.remove(document)?)))
            .collect())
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
        let documents = self.page_documents_at(page, to)?;
        let mut targets = Vec::new();
        for (document, target) in self.heads_at(&documents, to)? {
            let doc = self.doc(&document)?;
            if model::has_all(doc, &target) {
                targets.push((document, target));
            } else if document == Document::Page(page.clone()) {
                return Err(Error::Purged);
            }
        }
        let deleted = self.deleted_tables()?;
        let shown: Vec<Document> = targets
            .iter()
            .map(|(document, _)| document.clone())
            .collect();
        let before = self.indexed(&shown, &Parts::new())?;
        let mut touched = Vec::new();
        let mut copied = Vec::new();
        for (document, target) in targets {
            let doc = self.doc(&document)?;
            let current = doc.get_heads();
            if current == target {
                continue;
            }
            let hidden = match document {
                Document::Page(_) => deleted_views(doc, &target, &deleted),
                _ => HashSet::new(),
            };
            let patches: Vec<Patch> = doc
                .diff(&current, &target)
                .into_iter()
                .filter(|patch| !hidden.contains(&patch.obj))
                .collect();
            let filled = patch::filled(&patches);
            let mut ids = patch::Ids::default();
            patch::apply(doc, &mut ids, patches)?;
            let mut made = Made::default();
            for sequence in &filled {
                made.restored(doc, (sequence, &ids.of(sequence)), &target)?;
            }
            copied.extend(made.noted(&document));
            for view in &hidden {
                model::mark_deleted(doc, view)?;
            }
            touched.push(document);
        }
        if touched.is_empty() {
            return Err(Error::NoChange);
        }
        let mut workspace_changed = false;
        let mut pages = Vec::new();
        let tables: Vec<BlockId> = self.tables()?.into_iter().map(|table| table.id).collect();
        for document in &touched {
            match document {
                Document::Page(page) => {
                    let doc = self.doc(document)?;
                    section::migrate_page(doc)?;
                    crate::workspace_table::adopt_views(doc, &tables)?;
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
        }
        let revived = self.revive_app_tables(&pages)?;
        for table in &revived {
            self.relink_table(table)?;
            touched.push(Document::Table(table.clone()));
        }
        workspace_changed |= !revived.is_empty();
        if workspace_changed {
            touched.push(Document::Workspace);
        }
        let connections = self.restored_connections(&touched)?;
        let (linked, mut linked_changes) = connection::connect(self, connections)?;
        touched.extend(linked);
        linked_changes.extend(self.refresh_section_values(&mut touched, None)?);
        touched.sort_by_key(Document::key);
        touched.dedup();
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
        };
        let (mut changed, index) = self.reindex(&touched, before, &Parts::new())?;
        changed.append(&mut linked_changes);
        self.record(action, &touched, Vec::new(), index)?;
        Ok(Applied {
            action: id,
            created: None,
            changed,
            ran: Vec::new(),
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
        documents.extend(self.page_documents_at(page, to)?);
        let targets: HashMap<Document, Vec<ChangeHash>> =
            self.heads_at(&documents, to)?.into_iter().collect();
        let deleted = self.deleted_tables()?;
        let mut saved = Vec::new();
        for document in documents {
            let Ok(doc) = self.doc(&document) else {
                continue;
            };
            let bytes = match targets.get(&document) {
                Some(heads) if model::has_all(doc, heads) => {
                    let mut then = doc.fork_at(heads)?;
                    if let Document::Page(_) = document {
                        let at = then.get_heads();
                        for view in deleted_views(&then, &at, &deleted) {
                            model::mark_deleted(&mut then, &view)?;
                        }
                    }
                    then.save()
                }
                Some(_) if matches!(document, Document::Page(_)) => return Err(Error::Purged),
                _ => doc.save(),
            };
            saved.push((document, bytes));
        }
        Ok(saved)
    }
}
