use std::collections::{BTreeSet, HashSet};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::{CommitOptions, Transactable};
use automerge::{AutoCommit, ObjId, ROOT, ScalarValue};

use crate::app_files::stored_asset;
use crate::model::{self, APPS, AREAS, NAME, PAGES, TABLES};
use crate::root_map;
use crate::source::SOURCES;
use crate::store::{Store, Write};
use crate::workspace::{Recorded, header};
use crate::workspace_index::removed as removed_index;
use crate::{
    Action, ActionId, Actor, Applied, AreaId, AttachmentId, BlockId, Changed, Document, Error,
    Found, Mutation, Operation, Origin, PageId, Permission, ProposalId, Purge, SourceId, Workspace,
    clock, patch,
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
            Operation::Run { skipped, .. } => skipped
                .iter()
                .any(|skip| self.anywhere.contains(&skip.table.as_str())),
            _ => false,
        }
    }
}

fn redacted(
    mut action: Action,
    gone: &HashSet<Document>,
    marks: &Marks,
    created: bool,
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
    if let Operation::Run { skipped, .. } = &mut action.operation {
        skipped.clear();
    }
    if matches!(action.operation, Operation::Mutation(_)) {
        action
            .changes
            .retain(|(document, _)| !gone.contains(document));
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

fn ever_held(doc: &mut AutoCommit, map: &str) -> BTreeSet<String> {
    let Some(ObjId::Id(counter, actor, _)) = model::child(doc, &ROOT, map) else {
        return BTreeSet::new();
    };
    let map = ObjectId::Id(OpId(counter, actor));
    let mut held = BTreeSet::new();
    for change in doc.get_changes(&[]) {
        for op in change.decode().operations {
            if let (true, Key::Map(key), OpType::Make(_)) = (op.obj == map, op.key, op.action) {
                held.insert(key.to_string());
            }
        }
    }
    held
}

fn blank_name(doc: &mut AutoCommit, map: &str, id: &str) -> Result<(), Error> {
    let map = model::child(doc, &ROOT, map).ok_or(Error::NotFound)?;
    let entry = model::child(doc, &map, id).ok_or(Error::NotFound)?;
    crate::numbering::release(doc, &entry)?;
    Ok(doc.put(&entry, NAME, "")?)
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
    fn documents(&mut self) -> Result<Vec<Document>, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let tables = ever_held(workspace, TABLES);
        let areas = ever_held(workspace, AREAS);
        let apps = ever_held(workspace, APPS);
        let mut documents = vec![Document::Workspace];
        let app = |app: &String| Document::App(BlockId::stored(app));
        documents.extend(apps.iter().map(app));
        for area in areas {
            let area = Document::Area(AreaId::stored(&area));
            let pages = ever_held(self.doc(&area)?, PAGES);
            documents.push(area);
            documents.extend(
                pages
                    .iter()
                    .map(|page| Document::Page(PageId::stored(page))),
            );
        }
        for table in tables {
            let table = BlockId::stored(&table);
            documents.extend(self.all_row_pages(&table)?.into_iter().map(Document::Page));
            documents.push(Document::Table(table));
        }
        Ok(documents)
    }

    pub fn forget_unused(&mut self, attachments: Vec<AttachmentId>) -> Result<(), Error> {
        for write in self.forgotten(attachments.into_iter().collect(), &HashSet::new(), None)? {
            if let Write::Forget { attachment } = write {
                self.store.forget(&attachment)?;
            }
        }
        Ok(())
    }

    pub(crate) fn forgotten(
        &mut self,
        candidates: HashSet<AttachmentId>,
        gone: &HashSet<Document>,
        denied: Option<&ProposalId>,
    ) -> Result<Vec<Write>, Error> {
        let mut unused = candidates;
        if unused.is_empty() {
            return Ok(Vec::new());
        }
        let pending: Vec<String> = self
            .proposals()?
            .iter()
            .filter(|proposal| Some(&proposal.id) != denied)
            .filter_map(|proposal| serde_json::to_string(&proposal.steps).ok())
            .collect();
        unused.retain(|attachment| {
            !pending
                .iter()
                .any(|text| text.contains(attachment.as_str()))
        });
        for document in self.documents()? {
            if unused.is_empty() {
                break;
            }
            if gone.contains(&document) {
                continue;
            }
            let used = self.visiting(document.clone(), |w| {
                Ok(attachments(w.doc(&document)?, Some(&unused)))
            });
            match used {
                Ok(used) => unused.retain(|attachment| !used.contains(attachment)),
                Err(Error::NotFound) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(unused
            .into_iter()
            .map(|attachment| Write::Forget { attachment })
            .collect())
    }

    fn creates(&mut self, action: &Action, page: &PageId) -> Result<bool, Error> {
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
            let doc = self.doc(document)?;
            let Some(change) = doc.get_change_by_hash(hash) else {
                continue;
            };
            if patch::touched(&patch::of_change(doc, &change))
                .iter()
                .any(|(_, key)| key == page.as_str())
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn purge(&mut self, actor: &Actor, target: &Purge) -> Result<Applied, Error> {
        self.permit(actor)?;
        let mut documents = Vec::new();
        let purged = self.purging(actor, target, &mut documents);
        if purged.is_err() {
            self.rollback();
            for document in &documents {
                self.docs.remove(document);
            }
            let document = match target {
                Purge::Page(page) => Document::Page(page.clone()),
                Purge::Table(table) => Document::Table(table.clone()),
                Purge::Source(source) => Document::Source(source.clone()),
                Purge::App(app) => Document::App(app.clone()),
            };
            self.docs.remove(&document);
        }
        purged
    }

    pub fn clear_log(&mut self) -> Result<(), Error> {
        self.store.clear_log()
    }

    fn removed_under(&mut self, page: &PageId) -> Result<Vec<SourceId>, Error> {
        if self.page_lives(page)? {
            return Ok(Vec::new());
        }
        let Some((area, _)) = self.any_page(page) else {
            return Ok(Vec::new());
        };
        let doc = self.doc(&Document::Area(area))?;
        let pages = model::placements(doc, PAGES);
        let mut chain = vec![page.as_str().to_string()];
        while let Some((_, Some(parent), _)) =
            pages.iter().find(|(id, _, _)| chain.last() == Some(id))
        {
            if chain.contains(parent) {
                return Err(Error::Refused(IN_A_CIRCLE.into()));
            }
            chain.push(parent.clone());
        }
        let mut under = vec![page.as_str().to_string()];
        let mut at = 0;
        while let Some(parent) = under.get(at).cloned() {
            at += 1;
            under.extend(
                pages
                    .iter()
                    .filter(|(_, up, deleted)| *deleted && up.as_deref() == Some(parent.as_str()))
                    .map(|(id, _, _)| id.clone()),
            );
        }
        Ok(model::placements(doc, SOURCES)
            .into_iter()
            .filter(|(_, parent, deleted)| {
                *deleted && parent.as_ref().is_some_and(|parent| under.contains(parent))
            })
            .map(|(id, _, _)| SourceId::stored(&id))
            .collect())
    }

    fn purging(
        &mut self,
        actor: &Actor,
        target: &Purge,
        documents: &mut Vec<Document>,
    ) -> Result<Applied, Error> {
        let (document, removed) = match target {
            Purge::Page(page) => {
                self.doc(&Document::Page(page.clone()))?;
                if self
                    .docs
                    .get(&Document::Page(page.clone()))
                    .is_some_and(|loaded| loaded.chunks == 0)
                {
                    return Err(Error::NoChange);
                }
                (Document::Page(page.clone()), false)
            }
            Purge::Table(table) => {
                let deleted = self.table_name(table)?.is_none();
                if deleted && self.any_table_name(table).is_none() {
                    return Err(Error::NotFound);
                }
                (Document::Table(table.clone()), deleted)
            }
            Purge::Source(source) => {
                if self.area_of_source(source).is_ok() {
                    return Err(Error::NotFound);
                }
                self.doc(&Document::Source(source.clone()))?;
                (Document::Source(source.clone()), true)
            }
            Purge::App(app) => {
                let doc = self.doc(&Document::Workspace)?;
                if model::live(doc, APPS, app.as_str()).is_some() {
                    return Err(Error::NotFound);
                }
                self.doc(&Document::App(app.clone()))?;
                (Document::App(app.clone()), true)
            }
        };
        let sources = match target {
            Purge::Page(page) => self.removed_under(page)?,
            Purge::Source(source) => vec![source.clone()],
            Purge::Table(_) | Purge::App(_) => Vec::new(),
        };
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
        };
        let message = header(&action);
        let owned = match target {
            Purge::App(app) => self.app_tables(app)?,
            _ => Vec::new(),
        };
        let mut row_pages = Vec::new();
        for table in owned.iter().chain(match target {
            Purge::Table(table) => Some(table),
            _ => None,
        }) {
            row_pages.extend(self.pages_of_gone_rows(table)?);
        }
        let mut under: Vec<Document> = owned.iter().cloned().map(Document::Table).collect();
        under.extend(row_pages.iter().cloned().map(Document::Page));
        let mut candidates = attachments(self.doc(&document)?, None);
        for kept in &under {
            let held = self.visiting(kept.clone(), |w| {
                Ok::<_, Error>(attachments(w.doc(kept)?, None))
            })?;
            candidates.extend(held);
        }
        under.extend(sources.iter().cloned().map(Document::Source));
        let mut gone: HashSet<Document> = under.iter().cloned().collect();
        gone.insert(document.clone());
        let mut recorded = Recorded::default();
        let tables = match target {
            Purge::Table(table) => std::slice::from_ref(table),
            _ => &owned[..],
        };
        for table in tables {
            recorded.writes.extend(self.forget_starts(table, removed)?);
        }
        let vanished = match target {
            Purge::Page(page) => !self.page_lives(page)?,
            _ => removed,
        };
        let mut marks = match target {
            Purge::Table(table) if removed => Marks {
                anywhere: vec![table.as_str()],
                ..Marks::default()
            },
            Purge::App(app) => Marks {
                anywhere: std::iter::once(app.as_str())
                    .chain(owned.iter().map(BlockId::as_str))
                    .collect(),
                ..Marks::default()
            },
            Purge::Table(_) | Purge::Source(_) => Marks::default(),
            Purge::Page(page) => Marks {
                pages: HashSet::from([page.as_str()]),
                ..Marks::default()
            },
        };
        marks.anywhere.extend(sources.iter().map(SourceId::as_str));
        let ids: Vec<&str> = marks.anywhere.iter().chain(&marks.pages).copied().collect();
        let own: Vec<&str> = row_pages.iter().map(PageId::as_str).collect();
        let mut proposals = false;
        for ids in [vanished.then_some(ids), Some(own.clone())]
            .into_iter()
            .flatten()
        {
            if let Some(named) = self.forget_about(&ids)? {
                candidates.extend(named);
                proposals = true;
            }
        }
        marks.pages.extend(own);
        let scanned = match target {
            Purge::Table(_) if !removed => {
                let both = [document.clone(), Document::Workspace];
                Some(both.into_iter().chain(under.iter().cloned()).collect())
            }
            Purge::Page(page) if sources.is_empty() => {
                let mut scanned = vec![document.clone()];
                scanned.extend(self.any_page(page).map(|(area, _)| Document::Area(area)));
                scanned.push(Document::Workspace);
                Some(scanned)
            }
            _ => None::<Vec<Document>>,
        };
        let mut rebuilt = Vec::new();
        let mut touched = Vec::new();
        match target {
            Purge::Page(_) => rebuilt.push(document.clone()),
            Purge::Table(table) if removed => {
                blank_name(self.doc(&Document::Workspace)?, TABLES, table.as_str())?;
                touched.push(Document::Workspace);
            }
            Purge::Table(_) => rebuilt.push(document.clone()),
            Purge::App(app) => {
                let doc = self.doc(&Document::Workspace)?;
                blank_name(doc, APPS, app.as_str())?;
                for table in &owned {
                    blank_name(doc, TABLES, table.as_str())?;
                }
                touched.push(Document::Workspace);
            }
            Purge::Source(_) => {}
        }
        if proposals {
            touched.push(Document::Workspace);
        }
        for document in touched {
            let doc = self.doc(&document)?;
            commit_step(doc, &message, &document, documents, &mut recorded)?;
        }
        let doomed = gone.iter().filter(|kept| removed || **kept != document);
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
                loaded.doc = fresh;
                loaded.past = None;
                loaded.chunks = 1;
                loaded.bytes = bytes;
                loaded.uncompressed = uncompressed;
                loaded.order = None;
                loaded.databases.clear();
            }
        }
        let mut redact: Vec<Action> = Vec::new();
        let mut before: Option<ActionId> = None;
        loop {
            let listed = self
                .store
                .history_strict(scanned.as_deref(), before.as_ref(), PAGE)?;
            let Some(last) = listed.last() else {
                break;
            };
            before = Some(last.id.clone());
            for kept in listed {
                let created = match target {
                    Purge::Page(page) => self.creates(&kept, page)?,
                    Purge::Table(_) | Purge::Source(_) | Purge::App(_) => false,
                };
                redact.extend(redacted(kept, &gone, &marks, created));
            }
        }
        let reviewed = redact.iter().any(|action| crate::by_agent(&action.actor));
        recorded.redact = redact;
        let forgotten = self.forgotten(candidates, &doomed, None)?;
        recorded.writes.extend(forgotten);
        let mut changed = Vec::new();
        if reviewed {
            changed.push(Changed::Reviews);
        }
        let mut index = Vec::new();
        if let Purge::Page(page) = target {
            index.extend(self.unindexed_page(page)?);
        }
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
            self.changes_of(kept, None, &mut changed, &mut index)?;
        }
        for source in &sources {
            index.push(removed_index(Found::Source, source.as_str()));
            if let Ok(area) = self.area_holding_source(source) {
                changed.push(Changed::Pages(area));
            }
        }
        if let (true, Purge::Table(table)) = (removed, target) {
            changed.push(Changed::Table(table.clone()));
        }
        if let Purge::App(app) = target {
            changed.push(Changed::Apps);
            changed.push(Changed::App(app.clone()));
            changed.extend(owned.iter().cloned().map(Changed::Table));
        }
        self.record_with(action, &[], Vec::new(), index, recorded)?;
        changed.dedup();
        Ok(Applied {
            action: id,
            created: None,
            changed,
            ran: Vec::new(),
            left: crate::Left::default(),
        })
    }
}
