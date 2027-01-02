use std::collections::{BTreeSet, HashMap, HashSet};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::{CommitOptions, Transactable};
use automerge::{AutoCommit, ObjId, ROOT, ScalarValue};

use crate::app_files::stored_asset;
use crate::model::{self, APPS, AREAS, NAME, PAGES, TABLES, TITLE, VIEWS};
use crate::root_map;
use crate::row_move;
use crate::row_page::{GoneRows, page_of};
use crate::source::SOURCES;
use crate::store::{Store, Write};
use crate::workspace::{Loaded, Recorded, header};
use crate::workspace_index::removed as removed_index;
use crate::{
    Action, ActionId, Actor, Applied, AreaId, AttachmentId, BlockId, Changed, Document, Error,
    Found, Mutation, Operation, Origin, PageId, Permission, ProposalId, Purge, SourceId, Workspace,
    clock, comment, connection, patch,
};

const PAGE: usize = 1_000;
const IN_A_CIRCLE: &str = "This Page lies among Pages that contain each other. Undo its deletion, move it to the top of its Area and the Pages you want to keep out of it, then delete it again.";

fn kind(operation: &Operation) -> String {
    match operation {
        Operation::Mutation(mutation) => serde_json::to_value(mutation)
            .ok()
            .and_then(|value| value.as_object()?.keys().next().cloned())
            .unwrap_or_default(),
        Operation::Proposed { .. } => "Proposed".into(),
        Operation::Denied { .. } => "Denied".into(),
        _ => String::new(),
    }
}

#[derive(Default)]
struct Removed {
    owned: Vec<BlockId>,
    subpages: Vec<PageId>,
    sources: Vec<SourceId>,
    apps: Vec<BlockId>,
    rows: Vec<Document>,
}

#[derive(Default)]
struct Marks<'a> {
    anywhere: Vec<&'a str>,
    pages: HashSet<&'a str>,
}

impl Marks<'_> {
    fn named_by(&self, operation: &Operation) -> bool {
        match operation {
            Operation::Mutation(mutation) => {
                let Ok(value) = serde_json::to_value(mutation) else {
                    return false;
                };
                let text = value.to_string();
                self.anywhere.iter().any(|id| text.contains(id))
                    || value
                        .as_object()
                        .and_then(|fields| fields.values().next())
                        .and_then(|fields| fields.get("page"))
                        .and_then(|page| page.as_str())
                        .is_some_and(|page| self.pages.contains(page))
            }
            Operation::Proposed { targets, .. } | Operation::Denied { targets, .. } => targets
                .iter()
                .map(String::as_str)
                .any(|target| self.anywhere.contains(&target) || self.pages.contains(target)),
            Operation::Run {
                skipped, filled, ..
            } => {
                let filled = filled.iter().map(|filled| &filled.table);
                let mut tables = skipped.iter().map(|skip| &skip.table).chain(filled);
                tables.any(|table| self.anywhere.contains(&table.as_str()))
            }
            _ => false,
        }
    }
}

#[derive(Default)]
struct Reverts {
    waiting: Vec<Option<(Action, Option<usize>)>>,
    by_target: HashMap<ActionId, Vec<usize>>,
    known: HashSet<ActionId>,
    emptied: HashSet<ActionId>,
    fresh: Vec<ActionId>,
}

impl Reverts {
    fn empty(&mut self, id: ActionId) {
        if self.emptied.insert(id.clone()) {
            self.fresh.push(id);
        }
    }

    fn add(&mut self, revert: Action, redacted: Option<usize>) {
        let Operation::Revert {
            reverted, purged, ..
        } = &revert.operation
        else {
            return;
        };
        if !self.known.insert(revert.id.clone()) || *purged || self.emptied.contains(&revert.id) {
            return;
        }
        for target in reverted {
            let waiting = self.by_target.entry(target.clone()).or_default();
            waiting.push(self.waiting.len());
        }
        let again = reverted.iter().find(|target| self.emptied.contains(target));
        self.fresh.extend(again.cloned());
        self.waiting.push(Some((revert, redacted)));
    }

    fn next(&mut self) -> Option<(Action, Option<usize>)> {
        loop {
            let id = self.fresh.last()?;
            let waiting = self.by_target.get_mut(id).and_then(Vec::pop);
            let Some(at) = waiting else {
                self.fresh.pop();
                continue;
            };
            if let Some((mut revert, redacted)) = self.waiting[at].take() {
                if let Operation::Revert { purged, .. } = &mut revert.operation {
                    *purged = true;
                }
                self.empty(revert.id.clone());
                return Some((revert, redacted));
            }
        }
    }
}

fn reaches_beyond(action: &Action, gone: &HashSet<Document>) -> bool {
    let held = |(document, _): &(Document, _)| gone.contains(document);
    action.changes.iter().any(held) && !action.changes.iter().all(held)
}

fn redacted(
    mut action: Action,
    gone: &HashSet<Document>,
    marks: &Marks,
    created: bool,
    connects: bool,
) -> Option<Action> {
    let touches = action
        .changes
        .iter()
        .any(|(document, _)| gone.contains(document));
    if !touches && !created && !marks.named_by(&action.operation) {
        return None;
    }
    action
        .heads
        .retain(|(document, _)| !gone.contains(document));
    match &mut action.operation {
        Operation::Run {
            skipped, filled, ..
        } => {
            skipped.clear();
            *filled = None;
        }
        Operation::Revert { copied, .. } | Operation::Restore { copied, .. } => {
            copied.retain(|run| !gone.contains(&run.document));
        }
        _ => {}
    }
    if connects || matches!(action.operation, Operation::Mutation(_)) {
        action
            .changes
            .retain(|(document, _)| !gone.contains(document));
    }
    if connects {
        return Some(action);
    }
    if matches!(
        action.operation,
        Operation::Mutation(_) | Operation::Proposed { .. } | Operation::Denied { .. }
    ) {
        action.operation = Operation::Purged {
            kind: kind(&action.operation),
        };
    }
    Some(action)
}

fn attachments(
    doc: &mut AutoCommit,
    wanted: Option<&HashSet<AttachmentId>>,
) -> HashSet<AttachmentId> {
    let mut found = HashSet::new();
    for change in doc.get_changes(&[]) {
        for op in change.decode().operations {
            if let OpType::Put(ScalarValue::Str(text)) = op.action
                && let Some(id) = AttachmentId::parse(&text)
                    .or_else(|| stored_asset(&text).map(|asset| asset.attachment))
                && wanted.is_none_or(|wanted| wanted.contains(&id))
            {
                found.insert(id);
            }
        }
    }
    found
}

fn all_changes(doc: &mut AutoCommit) -> Vec<automerge::Change> {
    if doc.pending_ops() == 0 {
        doc.get_changes(&[])
    } else {
        doc.clone().get_changes(&[])
    }
}

fn ever_held(doc: &mut AutoCommit, map: &str) -> BTreeSet<String> {
    let Some(ObjId::Id(counter, actor, _)) = model::child(doc, &ROOT, map) else {
        return BTreeSet::new();
    };
    let map = ObjectId::Id(OpId(counter, actor));
    let mut held = BTreeSet::new();
    for change in all_changes(doc) {
        for op in change.decode().operations {
            if let (true, Key::Map(key), OpType::Make(_)) = (op.obj == map, op.key, op.action) {
                held.insert(key.to_string());
            }
        }
    }
    held
}

fn bury(doc: &mut AutoCommit, map: &str, id: &str, name: &str) -> Result<(), Error> {
    let top = model::child(doc, &ROOT, map).ok_or(Error::NotFound)?;
    let entry = model::child(doc, &top, id).ok_or(Error::NotFound)?;
    crate::numbering::release(doc, &entry)?;
    doc.put(&entry, name, "")?;
    model::mark_purged(doc, map, id)
}

fn commit_step(
    fork: &mut AutoCommit,
    message: &str,
    document: &Document,
    documents: &mut Vec<Document>,
    recorded: &mut Recorded,
) -> Result<(), Error> {
    let options = CommitOptions::default()
        .with_message(message.to_owned())
        .with_time(clock::since_epoch().as_secs() as i64);
    let Some(made) = fork.commit_with(options) else {
        return Ok(());
    };
    let chunk = fork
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
    fn file_blocker(&mut self, document: &Document) -> Error {
        use crate::told_name::quoted;

        let mut stored = |map, id: &str| {
            let doc = self.doc(&Document::Workspace).ok()?;
            model::stored_in(doc, &model::child(doc, &ROOT, map)?, id)
        };
        let label = match document {
            Document::App(app) => {
                let entry = stored(APPS, app.as_str());
                let name = entry.as_ref().and_then(|e| e.get(NAME)).unwrap_or_default();
                let page = entry.as_ref().and_then(|e| e.get(model::PAGE));
                let mut label = format!("App {}", quoted(name));
                if let Some((_, title)) = page.and_then(|id| self.any_page(&PageId::stored(id))) {
                    label.push_str(&format!(" on Page {}", quoted(&title)));
                }
                label
            }
            Document::Area(area) => {
                let entry = stored(AREAS, area.as_str());
                let name = entry.as_ref().and_then(|e| e.get(NAME)).unwrap_or_default();
                format!("Area {}", quoted(name))
            }
            Document::Table(table) => format!(
                "Table {}",
                quoted(&self.any_table_name(table).unwrap_or_default())
            ),
            Document::Page(page) => {
                if let Some((_, name)) = self.any_page(page) {
                    format!("Page {}", quoted(&name))
                } else if let Ok(Some((table, row))) = self.row_named(page, false) {
                    let title = self.row_title(&table, &row).unwrap_or_default();
                    let name = self.any_table_name(&table).unwrap_or_default();
                    format!("row Page {} in Table {}", quoted(&title), quoted(&name))
                } else {
                    "Page".into()
                }
            }
            _ => "document".into(),
        };
        Error::Refused(format!("The unreadable {label} may still use these files."))
    }

    fn documents(&mut self, gone: Option<&HashSet<Document>>) -> Result<Vec<Document>, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let tables = ever_held(workspace, TABLES);
        let areas = ever_held(workspace, AREAS);
        let apps = ever_held(workspace, APPS);
        let mut documents = vec![Document::Workspace];
        let app = |app: &String| Document::App(BlockId::stored(app));
        documents.extend(apps.iter().map(app));
        for area in areas {
            let area = Document::Area(AreaId::stored(&area));
            match self.doc(&area) {
                Err(Error::Document(_)) if gone.is_some() => return Err(self.file_blocker(&area)),
                doc => doc?,
            };
            documents.push(area);
        }
        documents.extend(self.store.stored_pages()?.into_iter().map(Document::Page));
        for table in tables {
            let table = BlockId::stored(&table);
            let document = Document::Table(table.clone());
            if gone.is_some_and(|gone| gone.contains(&document)) && self.damaged.contains(&document)
            {
                continue;
            }
            match self.doc(&document) {
                Err(Error::NotFound) => {
                    let doc = self.doc(&Document::Workspace)?;
                    if model::is_purged(doc, TABLES, table.as_str()) {
                        continue;
                    }
                    return Err(self.file_blocker(&document));
                }
                Err(Error::Document(_)) if gone.is_some() => {
                    return Err(self.file_blocker(&document));
                }
                doc => doc?,
            };
            documents.push(document);
        }
        Ok(documents)
    }

    pub(crate) fn apps_only_on(
        &mut self,
        page: &PageId,
        mut apps: Vec<BlockId>,
    ) -> Result<Vec<BlockId>, Error> {
        if apps.is_empty() {
            return Ok(apps);
        }
        for doc in self.documents(None)? {
            if let Document::Page(other) = &doc
                && other != page
            {
                let views = self.visiting(doc.clone(), |w| w.views(other, 0, usize::MAX))?;
                for view in views {
                    if view.kind == crate::BlockKind::App {
                        apps.retain(|app| *app != view.block);
                    }
                }
                if apps.is_empty() {
                    break;
                }
            }
        }
        Ok(apps)
    }

    pub fn forget_unused(&mut self, attachments: Vec<AttachmentId>) -> Result<(), Error> {
        for write in self.forgotten(attachments.into_iter().collect(), None, None)? {
            if let Write::Forget { attachment } = write {
                self.store.forget(&attachment)?;
            }
        }
        Ok(())
    }

    pub(crate) fn shown_on(&mut self, holder: &Document) -> Result<Vec<PageId>, Error> {
        let doc = match self.doc(holder) {
            Err(Error::NotFound) => return Ok(Vec::new()),
            doc => doc?,
        };
        let views = model::sorted(doc, VIEWS).into_iter();
        let mut pages: Vec<PageId> = views
            .filter_map(|entry| entry.get(model::PAGE).map(PageId::stored))
            .collect();
        pages.sort_unstable();
        pages.dedup();
        Ok(pages)
    }

    pub(crate) fn forgotten(
        &mut self,
        candidates: HashSet<AttachmentId>,
        gone: Option<&HashSet<Document>>,
        denied: Option<&ProposalId>,
    ) -> Result<Vec<Write>, Error> {
        let mut unused = candidates;
        if unused.is_empty() {
            return Ok(Vec::new());
        }
        let pending: Vec<String> = self
            .stored_proposals()?
            .iter()
            .filter(|proposal| Some(&proposal.id) != denied)
            .filter_map(|proposal| serde_json::to_string(&proposal.steps).ok())
            .collect();
        unused.retain(|attachment| {
            !pending
                .iter()
                .any(|text| text.contains(attachment.as_str()))
        });
        for document in self.documents(gone)? {
            if unused.is_empty() {
                break;
            }
            if gone.is_some_and(|gone| gone.contains(&document)) {
                continue;
            }
            let used = self.visiting(document.clone(), |w| {
                Ok(attachments(w.doc(&document)?, Some(&unused)))
            });
            match used {
                Ok(used) => unused.retain(|attachment| !used.contains(attachment)),
                Err(Error::NotFound) => {}
                Err(Error::Document(_)) if gone.is_some() => {
                    return Err(self.file_blocker(&document));
                }
                Err(Error::Document(_)) => {
                    return Err(Error::Refused(
                        "An unreadable document may still use these files.".into(),
                    ));
                }
                Err(error) => return Err(error),
            }
        }
        Ok(unused
            .into_iter()
            .map(|attachment| Write::Forget { attachment })
            .collect())
    }

    fn only_connects(&mut self, action: &Action, gone: &HashSet<Document>) -> Result<bool, Error> {
        for (document, hash) in &action.changes {
            if !gone.contains(document) {
                continue;
            }
            let doc = match self.held(document) {
                Err(Error::Document(_)) => return Ok(false),
                held => held?,
            };
            let written = doc.and_then(|doc| crate::revision_changes::written(doc, hash));
            let connects = written.is_some_and(|written| {
                let mut operations = written.iter();
                operations.all(|(path, operation)| connection::connects(document, path, operation))
                    && (!written.is_empty() || matches!(action.operation, Operation::Revert { .. }))
            });
            if !connects {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn creates(&mut self, action: &Action, pages: &HashSet<&str>) -> Result<bool, Error> {
        if !matches!(
            action.operation,
            Operation::Mutation(
                Mutation::CreatePage { .. }
                    | Mutation::DuplicatePage { .. }
                    | Mutation::CreatePageFrom { .. }
                    | Mutation::EditTemplate { .. }
            )
        ) {
            return Ok(false);
        }
        for (document, hash) in &action.changes {
            if !matches!(document, Document::Area(_)) {
                continue;
            }
            let Ok(Some(patches)) = self.patches_of(document, hash) else {
                continue;
            };
            if patch::touched(&patches)
                .iter()
                .any(|(_, key)| pages.contains(key.as_str()))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn purge(&mut self, actor: &Actor, target: &Purge) -> Result<Applied, Error> {
        self.permit(actor)?;
        let groups = self.deletion_groups(Some(target))?;
        self.purge_group(actor, target, None, &groups)
    }

    pub(crate) fn purge_group(
        &mut self,
        actor: &Actor,
        target: &Purge,
        group: Option<&crate::Trashed>,
        groups: &[crate::Trashed],
    ) -> Result<Applied, Error> {
        let mut documents = Vec::new();
        let purged = self.purging(actor, target, group, groups, &mut documents);
        if purged.is_err() {
            self.rollback();
            for document in &documents {
                self.docs.remove(document);
            }
            if let Purge::Page(page) = target {
                self.docs.remove(&Document::Comments(page.clone()));
            }
            let document = target.document();
            self.docs.remove(&document);
        }
        purged
    }

    pub fn clear_log(&mut self) -> Result<(), Error> {
        self.store.clear_log()
    }

    fn rows_of_damaged_table(&mut self, table: &BlockId) -> Result<GoneRows, Error> {
        let mut rows = GoneRows::default();
        for page in self.store.stored_pages()? {
            let at = Document::Page(page.clone());
            let owner = self.visiting(at.clone(), |w| {
                Ok::<_, Error>(
                    w.held(&at)?
                        .and_then(|doc| crate::row_page::holder(doc, &page)),
                )
            });
            if !matches!(owner, Ok(Some((ref t, _))) if t == table) {
                continue;
            }
            rows.documents.push(at);
            let comments = Document::Comments(page);
            if self.is_stored(&comments)? {
                rows.documents.push(comments);
            }
        }
        Ok(rows)
    }

    fn unclaimed_rows(
        &mut self,
        table: &BlockId,
        GoneRows {
            documents: mut rows,
            received,
        }: GoneRows,
    ) -> Result<Vec<Document>, Error> {
        if rows.is_empty() {
            return Ok(rows);
        }
        let pages: HashSet<_> = rows
            .iter()
            .filter_map(|doc| match doc {
                Document::Page(page) | Document::Comments(page) => Some(page.clone()),
                _ => None,
            })
            .collect();
        let mut claimed = HashSet::new();
        for (id, _) in model::children(self.doc(&Document::Workspace)?, TABLES) {
            let other = BlockId::stored(&id);
            if &other == table || model::is_purged(self.doc(&Document::Workspace)?, TABLES, &id) {
                continue;
            }
            let doc = match self.doc(&Document::Table(other.clone())) {
                Err(Error::Document(_) | Error::NotFound) => return Ok(Vec::new()),
                doc => doc?,
            };
            claimed.extend(
                row_move::all_moved(doc, &other)
                    .iter()
                    .filter_map(|(row, _)| row_move::moved(doc, &other, row)?.closed),
            );
            for (row, entry) in crate::database::any_rows(doc, &other) {
                let page = page_of(doc, &other, &row);
                if !pages.contains(&page) || model::is_undone(doc, &entry) {
                    continue;
                }
                let left = model::flag(doc, &entry, model::DELETED)
                    && row_move::moved(doc, &other, &row).is_some();
                if left
                    && (row_move::kept(doc, &other, &row).is_none()
                        || received.get(&(other.clone(), row)) == Some(&page))
                {
                    continue;
                }
                claimed.insert(page);
            }
        }
        rows.retain(|doc| match doc {
            Document::Page(page) | Document::Comments(page) => !claimed.contains(page),
            _ => true,
        });
        Ok(rows)
    }

    pub(crate) fn table_area(&mut self, table: &BlockId) -> Result<Option<AreaId>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let entry = model::child(doc, &ROOT, TABLES)
            .and_then(|tables| model::child(doc, &tables, table.as_str()));
        let area = entry.and_then(|entry| model::string(doc, &entry, model::AREA));
        Ok(area.map(|area| AreaId::stored(&area)))
    }

    fn removed_under(
        &mut self,
        root: &Document,
        removed: bool,
        group: Option<&crate::Trashed>,
        separate: &HashSet<Document>,
    ) -> Result<Removed, Error> {
        let mut out = Removed::default();
        if matches!(root, Document::Source(_)) || !removed && matches!(root, Document::Page(_)) {
            return Ok(out);
        }
        let area = match (group, root) {
            (Some(entry), Document::App(app)) => match self.app_area(app) {
                Ok(area) => Some(area),
                Err(Error::Document(_) | Error::NotFound) => Some(entry.area.id.clone()),
                Err(error) => return Err(error),
            },
            (Some(entry), _) => Some(entry.area.id.clone()),
            (_, Document::Page(page)) => self.area_with(page)?,
            (_, Document::Table(table)) => self.table_area(table)?,
            (_, Document::App(app)) => Some(self.app_area(app)?),
            _ => None,
        };
        let mut children = HashMap::<PageId, Vec<Document>>::new();
        if let Some(area) = area {
            let at = Document::Area(area);
            let doc = self.doc(&at)?;
            if let Document::Page(page) = root {
                let mut seen = HashSet::new();
                let mut next = Some(page.to_string());
                while let Some(id) = next {
                    if !seen.insert(id.clone()) {
                        return Err(Error::Refused(IN_A_CIRCLE.into()));
                    }
                    next = model::child(doc, &ROOT, PAGES)
                        .and_then(|map| model::child(doc, &map, &id))
                        .and_then(|obj| model::string(doc, &obj, model::PARENT));
                }
            }
            for map in [PAGES, SOURCES, model::PLACES] {
                for (id, parent, deleted) in model::placements(doc, map) {
                    let (true, Some(parent)) = (deleted, parent) else {
                        continue;
                    };
                    if model::is_purged(doc, map, &id) {
                        continue;
                    }
                    let child = match map {
                        PAGES => Document::Page(PageId::stored(&id)),
                        SOURCES => Document::Source(SourceId::stored(&id)),
                        _ => Document::Table(BlockId::stored(&id)),
                    };
                    children
                        .entry(PageId::stored(&parent))
                        .or_default()
                        .push(child);
                }
            }
        }
        let doc = self.doc(&Document::Workspace)?;
        for (id, obj) in model::children(doc, APPS) {
            if model::deleted(doc, &obj)
                && !model::is_purged(doc, APPS, &id)
                && let Some(page) = model::string(doc, &obj, model::PAGE)
            {
                children
                    .entry(PageId::stored(&page))
                    .or_default()
                    .push(Document::App(BlockId::stored(&id)));
            }
        }
        let mut pending = vec![root.clone()];
        if let Some(entry) = group {
            pending.extend(entry.below.iter().map(|item| item.target.document()));
        }
        let mut seen = HashSet::new();
        while let Some(child) = pending.pop() {
            if !seen.insert(child.clone()) {
                continue;
            }
            let nested = &child != root;
            let protected = nested && separate.contains(&child);
            let legacy = group.is_none() && removed && matches!(root, Document::Page(_));
            if protected && !legacy {
                continue;
            }
            match child {
                Document::Page(page) => {
                    pending.extend(children.remove(&page).unwrap_or_default());
                    if nested && !protected {
                        out.subpages.push(page);
                    }
                }
                Document::App(app) => {
                    pending.extend(self.app_tables(&app)?.into_iter().map(Document::Table));
                    if nested {
                        out.apps.push(app);
                    }
                }
                Document::Source(source) => out.sources.push(source),
                Document::Table(table) => {
                    let doc = self.doc(&Document::Workspace)?;
                    if nested
                        && (model::live(doc, TABLES, table.as_str()).is_some()
                            || model::is_purged(doc, TABLES, table.as_str()))
                    {
                        continue;
                    }
                    let rows = match self.documents_of_gone_rows(&table) {
                        Err(Error::Document(_)) if group.is_some() => {
                            self.rows_of_damaged_table(&table)?
                        }
                        result => result?,
                    };
                    let rows = self.unclaimed_rows(&table, rows)?;
                    for row in &rows {
                        if let Document::Page(page) = row {
                            pending.extend(children.remove(page).unwrap_or_default());
                        }
                    }
                    out.rows.extend(rows);
                    if nested {
                        out.owned.push(table);
                    }
                }
                _ => unreachable!(),
            }
        }
        Ok(out)
    }

    fn redacting(
        &mut self,
        target: &Purge,
        gone: &HashSet<Document>,
        marks: &Marks,
        scanned: Option<&[Document]>,
        groups: &[crate::Trashed],
    ) -> Result<Vec<Action>, Error> {
        let names = Marks {
            anywhere: gone.iter().filter_map(Document::id).collect(),
            ..Marks::default()
        };
        let mut keep = HashSet::new();
        for entry in groups {
            if !gone.contains(&entry.item.target.document()) {
                keep.insert(entry.original.clone());
                keep.extend(entry.reverts.iter().cloned());
            }
        }
        let mut redact: Vec<Action> = Vec::new();
        let mut reverts = Reverts::default();
        let mut reached: HashSet<Document> = HashSet::new();
        let mut before: Option<ActionId> = None;
        loop {
            let listed = self.store.history_strict(scanned, before.as_ref(), PAGE)?;
            let Some(last) = listed.last() else {
                break;
            };
            before = Some(last.id.clone());
            for kept in listed {
                let created = match target {
                    Purge::Page(_) => self.creates(&kept, &marks.pages)?,
                    Purge::Table(_) | Purge::Source(_) | Purge::App(_) => false,
                };
                if keep.contains(&kept.id) {
                    redact.extend(redacted(kept, gone, marks, created, true));
                    continue;
                }
                let connects = !created
                    && reaches_beyond(&kept, gone)
                    && !marks.named_by(&kept.operation)
                    && !names.named_by(&kept.operation)
                    && self.only_connects(&kept, gone)?;
                let reverts_others = matches!(kept.operation, Operation::Revert { .. });
                let revert = reverts_others.then(|| kept.clone());
                let within: Vec<Document> = kept.changes.iter().map(|(at, _)| at.clone()).collect();
                match redacted(kept, gone, marks, created, connects) {
                    Some(found) if !connects => {
                        reverts.empty(found.id.clone());
                        reached.extend(within);
                        redact.push(found);
                    }
                    found => {
                        let at = found.is_some().then_some(redact.len());
                        redact.extend(found);
                        if let Some(revert) = revert {
                            reverts.add(revert, at);
                        }
                    }
                }
            }
        }
        let mut looked: HashSet<Document> = scanned.unwrap_or_default().iter().cloned().collect();
        loop {
            while let Some((revert, at)) = reverts.next() {
                reached.extend(revert.changes.iter().map(|(within, _)| within.clone()));
                match at {
                    Some(at) => redact[at].operation = revert.operation,
                    None => redact.push(revert),
                }
            }
            let further: Vec<Document> = reached.difference(&looked).cloned().collect();
            if scanned.is_none() || further.is_empty() {
                break;
            }
            let mut before: Option<ActionId> = None;
            loop {
                let listed = self
                    .store
                    .history_strict(Some(&further), before.as_ref(), PAGE)?;
                let Some(last) = listed.last() else {
                    break;
                };
                before = Some(last.id.clone());
                for kept in listed {
                    if !keep.contains(&kept.id) {
                        reverts.add(kept, None);
                    }
                }
            }
            looked.extend(further);
        }
        for action in &redact {
            if !matches!(
                action.operation,
                Operation::Purged { .. } | Operation::Revert { purged: true, .. }
            ) {
                continue;
            }
            for (document, _) in &action.changes {
                if matches!(document, Document::Area(_))
                    && let Err(error @ Error::Storage(_)) = self.doc(document)
                {
                    return Err(error);
                }
            }
        }
        Ok(redact)
    }

    fn purging(
        &mut self,
        actor: &Actor,
        target: &Purge,
        group: Option<&crate::Trashed>,
        groups: &[crate::Trashed],
        documents: &mut Vec<Document>,
    ) -> Result<Applied, Error> {
        let mut comments = None;
        let mut unwritten = false;
        let (document, removed) = match target {
            Purge::Page(page) => {
                if group.is_none() {
                    self.row_of(page)?;
                    self.doc(&Document::Page(page.clone()))?;
                }
                let said = Document::Comments(page.clone());
                comments = self.is_stored(&said)?.then_some(said);
                unwritten = self
                    .docs
                    .get(&Document::Page(page.clone()))
                    .is_some_and(|loaded| loaded.chunks == 0);
                if unwritten && comments.is_none() {
                    return Err(Error::NoChange);
                }
                let removed = !self.page_lives(page)?;
                if removed && self.area_with(page)?.is_none() && self.row_of(page)?.is_none() {
                    return Err(Error::NotFound);
                }
                (Document::Page(page.clone()), removed)
            }
            Purge::Table(table) => {
                let deleted = self.table_name(table)?.is_none();
                if deleted && self.any_table_name(table).is_none() {
                    return Err(Error::NotFound);
                }
                (Document::Table(table.clone()), deleted)
            }
            Purge::Source(source) => {
                match self.area_of_source(source) {
                    Err(Error::NotFound) => {}
                    found => return Err(found.err().unwrap_or(Error::NotFound)),
                }
                if group.is_none() {
                    self.doc(&Document::Source(source.clone()))?;
                }
                (Document::Source(source.clone()), true)
            }
            Purge::App(app) => {
                let doc = self.doc(&Document::Workspace)?;
                if model::live(doc, APPS, app.as_str()).is_some() {
                    return Err(Error::NotFound);
                }
                if group.is_none() {
                    self.doc(&Document::App(app.clone()))?;
                }
                (Document::App(app.clone()), true)
            }
        };
        let separate = groups
            .iter()
            .filter(|e| e.item.target != *target)
            .flat_map(|e| std::iter::once(&e.item).chain(&e.below))
            .map(|item| item.target.document())
            .collect();
        let Removed {
            owned,
            subpages,
            mut sources,
            apps,
            mut rows,
        } = self.removed_under(&document, removed, group, &separate)?;
        if let Purge::Source(source) = target {
            sources.push(source.clone());
        }
        for page in &subpages {
            rows.push(Document::Page(page.clone()));
            let comments = Document::Comments(page.clone());
            if self.is_stored(&comments)? {
                rows.push(comments);
            }
        }
        let id = ActionId::new()?;
        let mut action = Action {
            id: id.clone(),
            actor: actor.clone(),
            origin: Origin::Ui,
            permission: Permission::Owner,
            operation: Operation::Purge {
                target: target.clone(),
            },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            began: None,
            approver: None,
            quiet: false,
            turn: None,
        };
        let message = header(&action, None);
        let mut under = Vec::new();
        under.extend(owned.iter().cloned().map(Document::Table));
        under.extend(apps.iter().cloned().map(Document::App));
        under.extend(rows.iter().cloned());
        under.extend(comments.clone());
        let mut candidates = HashSet::new();
        for kept in std::iter::once(&document).chain(&under) {
            let held = self.visiting(kept.clone(), |w| {
                Ok::<_, Error>(attachments(w.doc(kept)?, None))
            });
            match held {
                Err(Error::Document(_) | Error::NotFound) if group.is_some() => (),
                found => candidates.extend(found?),
            }
        }
        under.extend(sources.iter().cloned().map(Document::Source));
        let mut gone: HashSet<Document> = under.iter().cloned().collect();
        gone.insert(document.clone());
        let mut recorded = Recorded::default();
        let tables = owned.iter().chain(match target {
            Purge::Table(table) => Some(table),
            _ => None,
        });
        for table in tables.clone() {
            recorded
                .writes
                .extend(self.forget_starts(table, removed || owned.contains(table))?);
        }
        for document in &under {
            if let Document::Comments(page) = document {
                recorded.writes.extend(self.forget_mentions(page)?);
            }
        }
        let mut marks = match target {
            Purge::Table(table) if removed => Marks {
                anywhere: vec![table.as_str()],
                ..Marks::default()
            },
            Purge::App(app) => Marks {
                anywhere: vec![app.as_str()],
                ..Marks::default()
            },
            Purge::Table(_) | Purge::Source(_) => Marks::default(),
            Purge::Page(page) => Marks {
                pages: HashSet::from([page.as_str()]),
                ..Marks::default()
            },
        };
        marks.anywhere.extend(apps.iter().map(BlockId::as_str));
        marks.anywhere.extend(owned.iter().map(BlockId::as_str));
        marks.anywhere.extend(sources.iter().map(SourceId::as_str));
        let ids: Vec<&str> = marks.anywhere.iter().chain(&marks.pages).copied().collect();
        let own: Vec<&str> = rows.iter().filter_map(Document::id).collect();
        marks.pages.extend(own.iter().copied());
        let scanned = match target {
            Purge::Table(_) if !removed => {
                let both = [document.clone(), Document::Workspace];
                Some(both.into_iter().chain(under.iter().cloned()).collect())
            }
            Purge::Page(page)
                if sources.is_empty()
                    && owned.is_empty()
                    && subpages.is_empty()
                    && apps.is_empty() =>
            {
                let mut scanned = vec![document.clone()];
                scanned.extend(comments.clone());
                let area = self.area_with(page)?;
                scanned.extend(area.map(Document::Area));
                scanned.push(Document::Workspace);
                Some(scanned)
            }
            _ => None::<Vec<Document>>,
        };
        let redact = self.redacting(target, &gone, &marks, scanned.as_deref(), groups)?;
        let mut proposals = false;
        for ids in [removed.then_some(ids), Some(own)].into_iter().flatten() {
            if let Some(named) = self.forget_about(&ids)? {
                candidates.extend(named);
                proposals = true;
            }
        }
        let mut rebuilt = Vec::new();
        let mut touched = Vec::new();
        match target {
            Purge::Page(page) if removed => {
                if let Some(area) = self.area_with(page)? {
                    let area = Document::Area(area);
                    bury(self.doc(&area)?, PAGES, page.as_str(), TITLE)?;
                    for child in &subpages {
                        bury(self.doc(&area)?, PAGES, child.as_str(), TITLE)?;
                    }
                    touched.push(area);
                }
            }
            Purge::Page(_) => {
                if !unwritten {
                    rebuilt.push(document.clone());
                }
                if let Some(comments) = &comments
                    && comment::sweep(self.doc(comments)?)?
                {
                    rebuilt.push(comments.clone());
                }
            }
            Purge::Table(table) if removed => {
                bury(
                    self.doc(&Document::Workspace)?,
                    TABLES,
                    table.as_str(),
                    NAME,
                )?;
                touched.push(Document::Workspace);
            }
            Purge::Table(_) => rebuilt.push(document.clone()),
            Purge::App(app) => {
                let doc = self.doc(&Document::Workspace)?;
                bury(doc, APPS, app.as_str(), NAME)?;
                touched.push(Document::Workspace);
            }
            Purge::Source(_) => {}
        }
        if !owned.is_empty() || !apps.is_empty() {
            let doc = self.doc(&Document::Workspace)?;
            for app in &apps {
                bury(doc, APPS, app.as_str(), NAME)?;
            }
            for table in &owned {
                bury(doc, TABLES, table.as_str(), NAME)?;
            }
            touched.push(Document::Workspace);
        }
        if removed {
            if tables.clone().next().is_some() {
                for document in separate.difference(&gone) {
                    let Document::Table(copy) = document else {
                        continue;
                    };
                    match self.held(document) {
                        Err(Error::Document(_)) | Ok(None) => continue,
                        Err(error) => return Err(error),
                        Ok(Some(_)) => {}
                    }
                    let purged = |id: &BlockId| gone.contains(&Document::Table(id.clone()));
                    if !self.refresh_copied_links(copy, purged)?.is_empty() {
                        touched.push(document.clone());
                    }
                }
            }
            let holders = tables.cloned().map(Document::Table);
            let app = matches!(target, Purge::App(_)).then(|| document.clone());
            for holder in holders
                .chain(app)
                .chain(apps.iter().cloned().map(Document::App))
            {
                let pages = match self.shown_on(&holder) {
                    Err(Error::Document(_)) if group.is_some() => continue,
                    shown => shown?,
                };
                for page in pages {
                    let within = Document::Page(page.clone());
                    if gone.contains(&within) {
                        continue;
                    }
                    let turns = match self.turned_views(&page, false) {
                        Err(Error::NotFound) => false,
                        turned => !turned?.0.is_empty(),
                    };
                    if !turns || !self.page_lives(&page)? {
                        continue;
                    }
                    self.settle_lost(&page, false)?;
                    touched.push(within);
                }
            }
        }
        for source in &sources {
            let area = Document::Area(self.area_holding_source(source)?);
            model::mark_purged(self.doc(&area)?, SOURCES, source.as_str())?;
            touched.push(area);
            self.forget_file(source)?;
        }
        if proposals {
            touched.push(Document::Workspace);
        }
        for document in touched {
            let doc = self.doc(&document)?;
            commit_step(doc, &message, &document, documents, &mut recorded)?;
        }
        let doomed = gone.iter().filter(|gone| !rebuilt.contains(gone));
        let doomed: HashSet<Document> = doomed.cloned().collect();
        for gone in &doomed {
            recorded.writes.push(Write::Remove {
                document: gone.clone(),
            });
            recorded.dropped.push(gone.clone());
            self.docs.remove(gone);
        }
        for kept in rebuilt {
            let mut fresh = match &kept {
                Document::Page(page) if self.row_of(page)?.is_some() => {
                    self.unwritten_row_page(page)?.doc
                }
                Document::Comments(page) => comment::begin(&self.device, page)?.doc,
                _ => root_map::document(root_map::names(&kept), &self.device),
            };
            let doc = self.doc(&kept)?;
            patch::rebuild(doc, &mut fresh)?;
            let options = || {
                CommitOptions::default()
                    .with_message(message.clone())
                    .with_time(clock::since_epoch().as_secs() as i64)
            };
            let made = match fresh.commit_with(options()) {
                Some(made) => made,
                None => fresh.empty_change(options()),
            };
            let snapshot = fresh.save();
            let bytes = snapshot.len();
            let uncompressed = fresh.save_nocompress().len();
            action.changes.push((kept.clone(), made));
            recorded.writes.push(Write::Replace {
                document: kept.clone(),
                snapshot,
            });
            recorded.dropped.push(kept.clone());
            if let Some(loaded) = self.docs.get_mut(&kept) {
                *loaded = Loaded {
                    uncompressed,
                    ..Loaded::new(fresh, 1)
                };
                loaded.was_packed(bytes);
            }
        }
        let reviewed = redact.iter().any(|action| crate::by_agent(&action.actor));
        recorded.redact = redact;
        let forgotten = self.forgotten(candidates, Some(&doomed), None)?;
        recorded.writes.extend(forgotten);
        let mut changed = Vec::new();
        if reviewed {
            changed.push(Changed::Reviews);
        }
        let mut index = Vec::new();
        if proposals {
            changed.push(Changed::Proposals);
        }
        let shown: Vec<Document> = action
            .changes
            .iter()
            .map(|(kept, _)| kept.clone())
            .chain(documents.iter().cloned())
            .collect();
        for kept in &shown {
            let part = (kept == &Document::Workspace)
                .then(|| crate::revision::Part::Entries(HashSet::new()));
            self.changes_of(kept, part.as_ref(), &mut changed, &mut index)?;
        }
        for source in &sources {
            index.push(removed_index(Found::Source, source.as_str()));
            let area = self.area_holding_source(source)?;
            changed.push(Changed::Pages(area));
            changed.extend(self.drawn_from(source));
        }
        if let (true, Purge::Table(table)) = (removed, target) {
            changed.push(Changed::Table(table.clone()));
        }
        if let Purge::App(app) = target {
            changed.push(Changed::Apps);
            changed.push(Changed::App(app.clone()));
        }
        changed.extend(owned.iter().cloned().map(Changed::Table));
        self.record_with(action, &[], Vec::new(), index, recorded, &mut changed)?;
        for gone in &doomed {
            self.docs.remove(gone);
        }
        changed.dedup();
        Ok(Applied::new(id, changed))
    }
}
