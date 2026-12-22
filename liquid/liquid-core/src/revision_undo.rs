use std::collections::{HashMap, HashSet};

use automerge::transaction::CommitOptions;
use automerge::{AutoCommit, ChangeHash, ROOT};

use crate::connection::{self, Connection};
use crate::model::{self, APPS, PAGES, TABLES, VIEWS};
use crate::revision::{HISTORY_BATCH, revertable, together};
use crate::revision_step::{Gone, changed_later, step, take_back, visibly_changed};
use crate::row_page::id_of;
use crate::source::SOURCES;
use crate::store::Store;
use crate::workspace::{Recorded, Workspace, Written, header};
use crate::{
    Action, ActionId, Actor, Applied, BlockId, BlockKind, Changed, Database, Document, Error,
    Mutation, Operation, Origin, PageId, Permission, RevertKind, SourceId, Target, ViewId, section,
};

enum Visit {
    Next,
    Take,
    Stop,
}

pub(crate) fn reverters(recent: &[Action]) -> HashMap<ActionId, ActionId> {
    let mut by = HashMap::new();
    for action in recent.iter().rev() {
        if let Operation::Revert { reverted, .. } = &action.operation {
            by.extend(reverted.iter().map(|id| (id.clone(), action.id.clone())));
        }
    }
    by
}

pub(crate) fn carrier(by: &HashMap<ActionId, ActionId>, id: &ActionId) -> ActionId {
    let mut current = id;
    for _ in 0..by.len() {
        let Some(redo) = by.get(current).and_then(|undo| by.get(undo)) else {
            break;
        };
        current = redo;
    }
    current.clone()
}

pub(crate) fn commit_step(
    fork: &mut AutoCommit,
    message: &str,
    document: &Document,
    documents: &mut Vec<Document>,
    recorded: &mut Recorded,
) -> Result<(), Error> {
    let options = CommitOptions::default().with_message(message.to_owned());
    match fork.commit_with(options) {
        Some(made) => keep_change(fork, made, document, documents, recorded),
        None => Ok(()),
    }
}

fn join(
    doc: &mut AutoCommit,
    message: &str,
    document: &Document,
    documents: &mut Vec<Document>,
    recorded: &mut Recorded,
) -> Result<(), Error> {
    if doc.get_heads().len() < 2 {
        return Ok(());
    }
    let made = doc.empty_change(CommitOptions::default().with_message(message.to_owned()));
    keep_change(doc, made, document, documents, recorded)
}

fn keep_change(
    doc: &mut AutoCommit,
    made: ChangeHash,
    document: &Document,
    documents: &mut Vec<Document>,
    recorded: &mut Recorded,
) -> Result<(), Error> {
    let chunk = doc
        .get_change_by_hash(&made)
        .ok_or(Error::NotFound)?
        .bytes()
        .into_owned();
    if !documents.contains(document) {
        documents.push(document.clone());
    }
    recorded.merged.push((document.clone(), made, chunk));
    Ok(())
}

impl<S: Store> Workspace<S> {
    pub fn revert(&mut self, actor: &Actor, ids: &[ActionId]) -> Result<Applied, Error> {
        self.permit(actor)?;
        let recent = self.reaching(ids)?;
        let by = reverters(&recent);
        let mut carriers: Vec<ActionId> = Vec::new();
        for id in ids {
            let carried = carrier(&by, id);
            if !carriers.contains(&carried) {
                carriers.push(carried);
            }
        }
        let actions = self.actions(&carriers)?;
        if actions.iter().any(|action| !revertable(action)) {
            return Err(Error::Purged);
        }
        self.revert_actions(actor, &actions, RevertKind::Revert)
    }

    fn revert_actions(
        &mut self,
        actor: &Actor,
        actions: &[Action],
        kind: RevertKind,
    ) -> Result<Applied, Error> {
        if actions
            .iter()
            .any(|action| action.changes.is_empty() || !self.kept(action))
        {
            return Err(Error::Purged);
        }
        let affected: Vec<ActionId> = actions.iter().map(|action| action.id.clone()).collect();
        self.readable_after(&affected)?;
        let mut stepped: Vec<Document> = Vec::new();
        for (document, _) in actions
            .iter()
            .flat_map(|action| action.changes.iter().rev())
        {
            if !stepped.contains(document) {
                stepped.push(document.clone());
            }
        }
        for document in &stepped {
            let gone = self.gone_from(document)?;
            let doc = self.doc(document).map_err(|_| Error::Purged)?;
            if let Some(step) = step(doc, actions, document)?
                && changed_later(doc, document, &step, &gone)
            {
                return Err(Error::Conflict);
            }
        }
        let id = ActionId::new()?;
        let action = Action {
            id: id.clone(),
            actor: actor.clone(),
            origin: Origin::Ui,
            permission: Permission::Owner,
            operation: Operation::Revert {
                reverted: actions.iter().map(|action| action.id.clone()).collect(),
                kind,
                purged: false,
            },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            approver: None,
        };
        let message = header(&action);
        let mut documents = Vec::new();
        let before = self.indexed(&stepped)?;
        let repositories = self.repositories()?;
        let shown = self.shown_in(&stepped)?;
        let held = self.live_connections(&stepped)?;
        let merged = self
            .merge_reverts(&stepped, actions, &message, &mut documents)
            .and_then(|mut recorded| {
                for document in self.reconnect(&stepped, &shown, held)? {
                    commit_step(
                        self.doc(&document)?,
                        &message,
                        &document,
                        &mut documents,
                        &mut recorded,
                    )?;
                }
                self.refuse_repository_clash(&repositories)?;
                self.settle(id, action, &documents, recorded, &stepped, before)
            });
        if merged.is_err() {
            self.rollback();
            for document in &documents {
                self.docs.remove(document);
            }
        }
        merged
    }

    fn shown_in(&mut self, documents: &[Document]) -> Result<HashSet<Document>, Error> {
        let mut shown = HashSet::new();
        for document in documents {
            match document {
                Document::Workspace => {
                    let tables = self.tables()?.into_iter();
                    shown.extend(tables.map(|table| Document::Table(table.id)));
                }
                Document::Area(area) => {
                    let pages = self.pages(area)?.into_iter();
                    shown.extend(pages.map(|page| Document::Page(page.id)));
                    let sources = self.sources(area)?.into_iter();
                    shown.extend(sources.map(|source| Document::Source(source.id)));
                }
                Document::Table(table) => shown.extend(self.held_row_pages(table)?),
                _ => {}
            }
        }
        Ok(shown)
    }

    fn held_row_pages(&mut self, table: &BlockId) -> Result<Vec<Document>, Error> {
        let (_, index) = self.database_index(table)?;
        let rows = index.written_rows();
        Ok(rows.map(|row| Document::Page(id_of(table, row))).collect())
    }

    pub(crate) fn live_row_pages(
        &mut self,
        documents: &[Document],
    ) -> Result<HashSet<Document>, Error> {
        let mut pages = HashSet::new();
        for document in documents {
            if let Document::Table(table) = document
                && self.table_name(table)?.is_some()
            {
                pages.extend(self.held_row_pages(table)?);
            }
        }
        Ok(pages)
    }

    fn moved(&mut self, moved: Vec<Document>) -> Result<Vec<Document>, Error> {
        let mut all = moved.clone();
        for document in &moved {
            if let Document::Table(table) = document {
                all.extend(self.held_row_pages(table)?);
            }
        }
        Ok(all)
    }

    pub(crate) fn stale_views(&mut self, came: &[Document]) -> Result<Vec<Connection>, Error> {
        let mut stale = Vec::new();
        for document in came {
            let Document::Table(table) = document else {
                continue;
            };
            for (page, view) in self.table_views(table)? {
                let shown = self.area_of(&page).is_ok()
                    && matches!(self.view(&page, &view)?, Some(shown) if shown.block == *table);
                if !shown {
                    let holder = document.clone();
                    stale.push(Connection::View { holder, page, view });
                }
            }
        }
        Ok(stale)
    }

    pub(crate) fn live_connections(
        &mut self,
        documents: &[Document],
    ) -> Result<Vec<Connection>, Error> {
        let mut live = Vec::new();
        for document in documents {
            let shown = match document {
                Document::Page(page) => self.area_of(page).is_ok(),
                Document::Table(table) => self.table_name(table)?.is_some(),
                _ => false,
            };
            if shown {
                live.push(document.clone());
            }
        }
        self.connections_of(&live)
    }

    fn gone_from(&mut self, document: &Document) -> Result<Gone, Error> {
        let maps: &[&'static str] = match document {
            Document::Area(_) => &[PAGES, SOURCES],
            Document::Workspace => &[TABLES, APPS],
            Document::Page(_) => {
                let blocks: HashSet<String> = [TABLES, APPS]
                    .into_iter()
                    .map(|map| Ok(model::purged(self.doc(&Document::Workspace)?, map)))
                    .collect::<Result<Vec<_>, Error>>()?
                    .concat()
                    .into_iter()
                    .collect();
                let views = model::showing(self.doc(document)?, &blocks);
                return Ok(views.into_iter().map(|view| (VIEWS, view)).collect());
            }
            _ => return Ok(Gone::new()),
        };
        let doc = self.doc(document)?;
        let gone = maps.iter().flat_map(|map| {
            let ids = model::purged(doc, map).into_iter();
            ids.map(|id| (*map, id)).collect::<Vec<_>>()
        });
        Ok(gone.collect())
    }

    fn users_of_purged(&mut self) -> Result<Written, Error> {
        let mut written = Written::default();
        let tables = model::purged(self.doc(&Document::Workspace)?, TABLES);
        let mut gone: Vec<Target> = tables
            .iter()
            .map(|table| Target::Table(BlockId::stored(table)))
            .collect();
        for area in self.all_areas()? {
            let doc = self.doc(&Document::Area(area.id))?;
            let pages = model::purged(doc, PAGES);
            gone.extend(pages.iter().map(|id| Target::Page(PageId::stored(id))));
            let sources = model::purged(doc, SOURCES);
            gone.extend(
                sources
                    .iter()
                    .map(|id| Target::Source(SourceId::stored(id))),
            );
        }
        self.grants_left(&gone, &mut written)?;
        let unnamed = Database {
            name: String::new(),
            fields: Vec::new(),
        };
        for table in &tables {
            let table = BlockId::stored(table);
            let runs = self.automations()?.into_iter().any(|automation| {
                automation.setup.tables().any(|used| *used == table)
                    && (automation.attention.is_none() || automation.owner.as_ref() == Some(&table))
            });
            if runs {
                self.table_deleted(&table, &unnamed, &mut written)?;
                written.touched.push(Document::Workspace);
            }
        }
        Ok(written)
    }

    fn leave(&mut self, document: &Document) -> Result<Written, Error> {
        let (holder, map) = match document {
            Document::Page(page) => match self.any_page(page) {
                Some((area, _)) => (Document::Area(area), PAGES),
                None => return Ok(Written::default()),
            },
            Document::Source(source) => {
                (Document::Area(self.area_holding_source(source)?), SOURCES)
            }
            Document::Table(_) => (Document::Workspace, TABLES),
            _ => return Ok(Written::default()),
        };
        let doc = self.doc(&holder)?;
        let entry = document.id().and_then(|id| {
            let map = model::child(doc, &ROOT, map)?;
            model::child(doc, &map, id)
        });
        let Some(entry) = entry else {
            return Ok(Written::default());
        };
        let undone = model::is_undone(doc, &entry);
        model::revive(doc, &entry)?;
        let written = match document {
            Document::Page(page) => self.write_delete_page(page)?,
            Document::Source(source) => self.write_remove_source(source)?,
            Document::Table(table) => self.write_delete_table(table)?,
            _ => Written::default(),
        };
        if undone {
            model::mark_undone(self.doc(&holder)?, &entry)?;
        }
        Ok(written)
    }

    fn hide_purged(&mut self, page: &PageId) -> Result<(), Error> {
        let views = self.page(page)?.1.window(0, usize::MAX);
        let workspace = self.doc(&Document::Workspace)?;
        let lost: Vec<ViewId> = views
            .into_iter()
            .filter(|view| {
                let map = match view.kind {
                    BlockKind::Database => TABLES,
                    BlockKind::App => APPS,
                    _ => return false,
                };
                model::is_purged(workspace, map, view.block.as_str())
            })
            .map(|view| view.id)
            .collect();
        let (doc, order) = self.page(page)?;
        for view in &lost {
            if let Some(entry) = model::live(doc, VIEWS, view.as_str()) {
                model::mark_deleted(doc, &entry)?;
            }
            order.remove(view);
        }
        Ok(())
    }

    fn reconnect(
        &mut self,
        stepped: &[Document],
        shown: &HashSet<Document>,
        held: Vec<Connection>,
    ) -> Result<Vec<Document>, Error> {
        let mut written = if stepped.contains(&Document::Workspace) {
            self.users_of_purged()?
        } else {
            Written::default()
        };
        let now = self.shown_in(stepped)?;
        let came = self.moved(now.difference(shown).cloned().collect())?;
        let left = self.moved(shown.difference(&now).cloned().collect())?;
        for document in &left {
            let gone = self.leave(document)?;
            written.touched.extend(gone.touched);
        }
        let mut live = came.clone();
        live.extend(stepped.iter().cloned());
        for document in &live {
            if let Document::Page(page) = document {
                self.hide_purged(page)?;
            }
        }
        let connected = self.live_connections(&live)?;
        let mut lost = held;
        lost.extend(self.connections_of(&left)?);
        lost.extend(self.stale_views(&came)?);
        let kept: HashSet<&Connection> = connected.iter().collect();
        lost.retain(|connection| !kept.contains(connection));
        for (touched, _) in [
            connection::disconnect(self, lost)?,
            connection::connect(self, connected)?,
        ] {
            written.touched.extend(touched);
        }
        written.touched.extend(live);
        let mut changed = Vec::new();
        for document in stepped {
            match document {
                Document::Area(area) => changed.push(Changed::Pages(area.clone())),
                Document::Workspace => changed.push(Changed::Areas),
                Document::Table(table) => changed.push(Changed::Table(table.clone())),
                Document::Page(page) => {
                    let views = self.page(page)?.1.placed_views();
                    let blocks = views.map(|view| Changed::Block(page.clone(), view.block.clone()));
                    changed.extend(blocks);
                }
                _ => {}
            }
        }
        self.refresh_section_values(&mut written.touched, Some(&changed))?;
        written.touched.sort_by_key(Document::key);
        written.touched.dedup();
        Ok(written.touched)
    }

    fn merge_reverts(
        &mut self,
        stepped: &[Document],
        actions: &[Action],
        message: &str,
        documents: &mut Vec<Document>,
    ) -> Result<Recorded, Error> {
        let mut recorded = Recorded::default();
        let mut sections: Vec<(PageId, BlockId)> = Vec::new();
        let tables: Vec<BlockId> = self.tables()?.into_iter().map(|table| table.id).collect();
        let rows = self.rows_of(stepped)?;
        let mut changed = false;
        for document in stepped {
            let gone = self.gone_from(document)?;
            let doc = self.doc(document)?;
            let held = doc.get_heads();
            let Some(step) = step(doc, actions, document)? else {
                continue;
            };
            let Some(mut fork) = take_back(doc, document, &step, &gone)? else {
                continue;
            };
            commit_step(doc, message, document, documents, &mut recorded)?;
            commit_step(&mut fork, message, document, documents, &mut recorded)?;
            doc.merge(&mut fork)?;
            changed = changed || visibly_changed(doc, document, &held);
            if let Document::Page(page) = document {
                for block in section::migrate_page(doc)? {
                    sections.push((page.clone(), block));
                }
                crate::workspace_table::adopt_views(doc, &tables)?;
                commit_step(doc, message, document, documents, &mut recorded)?;
            }
            join(doc, message, document, documents, &mut recorded)?;
        }
        let mut registered = false;
        for (page, block) in &sections {
            registered |= self.register_section(page, block)?;
        }
        if registered {
            commit_step(
                self.doc(&Document::Workspace)?,
                message,
                &Document::Workspace,
                documents,
                &mut recorded,
            )?;
        }
        for document in self.remark_row_pages(stepped, &rows)? {
            commit_step(
                self.doc(&document)?,
                message,
                &document,
                documents,
                &mut recorded,
            )?;
        }
        if !changed {
            return Err(Error::NoChange);
        }
        Ok(recorded)
    }

    fn settle(
        &mut self,
        id: ActionId,
        action: Action,
        documents: &[Document],
        recorded: Recorded,
        stepped: &[Document],
        before: Vec<(crate::Found, String)>,
    ) -> Result<Applied, Error> {
        let (mut changed, index) = self.reindex(documents, stepped, before)?;
        changed.push(crate::Changed::Reviews);
        self.record_with(action, &[], Vec::new(), index, recorded)?;
        Ok(Applied {
            action: id,
            created: None,
            changed,
            ran: Vec::new(),
        })
    }

    fn own_newest_first(
        &mut self,
        actor: &Actor,
        mut visit: impl FnMut(&Action, &HashSet<ActionId>, bool, &HashSet<Document>) -> Visit,
    ) -> Result<Option<Action>, Error> {
        self.permit(actor)?;
        let mut undone = HashSet::new();
        let mut foreign: HashSet<Document> = HashSet::new();
        let mut before: Option<ActionId> = None;
        loop {
            let page = self.store.history(before.as_ref(), HISTORY_BATCH)?;
            let Some(last) = page.last() else {
                return Ok(None);
            };
            before = Some(last.id.clone());
            for action in page {
                if let Operation::Revert { reverted, .. } = &action.operation
                    && !undone.contains(&action.id)
                {
                    undone.extend(reverted.iter().cloned());
                }
                let by = match (&action.approver, &action.actor) {
                    (Some(approver), _) => approver,
                    (None, Actor::App { caller, .. }) => caller.as_ref(),
                    (None, other) => other,
                };
                if by != actor || action.origin != Origin::Ui {
                    foreign.extend(action.changes.iter().map(|(document, _)| document.clone()));
                    continue;
                }
                let kept = self.kept(&action);
                let verdict = visit(&action, &undone, kept, &foreign);
                foreign.clear();
                match verdict {
                    Visit::Next => {}
                    Visit::Take => return Ok(Some(action)),
                    Visit::Stop => return Ok(None),
                }
            }
        }
    }

    pub fn undo(&mut self, actor: &Actor) -> Result<Option<Applied>, Error> {
        let mut passed = HashSet::new();
        loop {
            let group = self.next_undo(actor, &passed)?;
            if group.is_empty() {
                return Ok(None);
            }
            match self.revert_actions(actor, &group, RevertKind::Undo) {
                Err(Error::NoChange) => passed.extend(group.into_iter().map(|action| action.id)),
                undone => return undone.map(Some),
            }
        }
    }

    fn next_undo(
        &mut self,
        actor: &Actor,
        passed: &HashSet<ActionId>,
    ) -> Result<Vec<Action>, Error> {
        let mut group: Vec<Action> = Vec::new();
        self.own_newest_first(actor, |action, undone, kept, foreign| {
            let counts = kept
                && !action.changes.is_empty()
                && !undone.contains(&action.id)
                && !passed.contains(&action.id)
                && match &action.operation {
                    Operation::Mutation(Mutation::FollowConversationTitle { .. }) => false,
                    Operation::Mutation(_) | Operation::Restore { .. } | Operation::App { .. } => {
                        true
                    }
                    Operation::Revert { kind, .. } => *kind != RevertKind::Undo,
                    _ => false,
                };
            let shared = group
                .iter()
                .flat_map(|member| &member.changes)
                .any(|(document, _)| foreign.contains(document));
            match group.last() {
                None if counts => group.push(action.clone()),
                None => {}
                Some(newer) if counts && !shared && together(newer, action) => {
                    group.push(action.clone());
                }
                Some(_) => return Visit::Stop,
            }
            Visit::Next
        })?;
        Ok(group)
    }

    pub fn redo(&mut self, actor: &Actor) -> Result<Option<Applied>, Error> {
        let mut passed = HashSet::new();
        while let Some(target) = self.next_redo(actor, &passed)? {
            let id = target.id.clone();
            match self.revert_actions(actor, &[target], RevertKind::Redo) {
                Err(Error::NoChange) => passed.insert(id),
                redone => return redone.map(Some),
            };
        }
        Ok(None)
    }

    fn next_redo(
        &mut self,
        actor: &Actor,
        passed: &HashSet<ActionId>,
    ) -> Result<Option<Action>, Error> {
        self.own_newest_first(actor, |action, undone, kept, _| {
            if undone.contains(&action.id)
                || passed.contains(&action.id)
                || matches!(action.operation, Operation::Keep { .. })
            {
                return Visit::Next;
            }
            if !kept {
                return Visit::Stop;
            }
            match &action.operation {
                Operation::Mutation(Mutation::FollowConversationTitle { .. })
                | Operation::Revert {
                    kind: RevertKind::Redo,
                    ..
                } => Visit::Next,
                Operation::Revert {
                    kind: RevertKind::Undo,
                    ..
                } => Visit::Take,
                _ => Visit::Stop,
            }
        })
    }
}
