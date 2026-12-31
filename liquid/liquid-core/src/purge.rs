use std::collections::{BTreeSet, HashMap, HashSet};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::{CommitOptions, Transactable};
use automerge::{AutoCommit, ObjId, ROOT, ScalarValue};

use crate::app_files::stored_asset;
use crate::model::{self, APPS, AREAS, NAME, PAGES, TABLES, TITLE, VIEWS};
use crate::root_map;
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
        gone: &HashSet<Document>,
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

    fn only_connects(&mut self, action: &Action, gone: &HashSet<Document>) -> Result<bool, Error> {
        for (document, hash) in &action.changes {
            if !gone.contains(document) {
                continue;
            }
            let doc = self.held(document)?;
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
            let patches = match self.patches_of(document, hash) {
                Err(_) if matches!(document, Document::Area(_)) => continue,
                patches => patches?,
            };
            let Some(patches) = patches else {
                continue;
            };
            if patch::touched(&patches)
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
                Purge::Page(page) => {
                    self.docs.remove(&Document::Comments(page.clone()));
                    Document::Page(page.clone())
                }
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

    fn removed_under(
        &mut self,
        page: &PageId,
        tables: &mut Vec<BlockId>,
        rows: &mut Vec<Document>,
    ) -> Result<Vec<SourceId>, Error> {
        if self.page_lives(page)? {
            return Ok(Vec::new());
        }
        let Some(area) = self.area_with(page)? else {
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
        let sources = model::placements(doc, SOURCES)
            .into_iter()
            .filter(|(_, parent, deleted)| {
                *deleted && parent.as_ref().is_some_and(|parent| under.contains(parent))
            })
            .map(|(id, _, _)| id)
            .filter(|id| !model::is_purged(doc, SOURCES, id))
            .map(|id| SourceId::stored(&id))
            .collect();

        let mut children = HashMap::<String, Vec<BlockId>>::new();
        for (id, parent, deleted) in model::placements(doc, model::PLACES) {
            if let (true, Some(page)) = (deleted, parent) {
                children.entry(page).or_default().push(BlockId::stored(&id));
            }
        }
        while let Some(page) = under.pop() {
            for table in children.remove(&page).unwrap_or_default() {
                let doc = self.doc(&Document::Workspace)?;
                if model::live(doc, TABLES, table.as_str()).is_some()
                    || model::is_purged(doc, TABLES, table.as_str())
                {
                    continue;
                }
                let gone = self.documents_of_gone_rows(&table)?;
                under.extend(gone.iter().filter_map(|doc| match doc {
                    Document::Page(page) => Some(page.to_string()),
                    _ => None,
                }));
                rows.extend(gone);
                tables.push(table);
            }
        }
        Ok(sources)
    }

    fn redacting(
        &mut self,
        target: &Purge,
        gone: &HashSet<Document>,
        marks: &Marks,
        scanned: Option<&[Document]>,
    ) -> Result<Vec<Action>, Error> {
        let names = Marks {
            anywhere: gone.iter().filter_map(Document::id).collect(),
            ..Marks::default()
        };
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
                    Purge::Page(page) => self.creates(&kept, page)?,
                    Purge::Table(_) | Purge::Source(_) | Purge::App(_) => false,
                };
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
                    reverts.add(kept, None);
                }
            }
            looked.extend(further);
        }
        Ok(redact)
    }

    fn purging(
        &mut self,
        actor: &Actor,
        target: &Purge,
        documents: &mut Vec<Document>,
    ) -> Result<Applied, Error> {
        let mut comments = None;
        let mut unwritten = false;
        let (document, removed) = match target {
            Purge::Page(page) => {
                self.row_of(page)?;
                self.doc(&Document::Page(page.clone()))?;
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
        let mut owned = match target {
            Purge::App(app) => self.app_tables(app)?,
            _ => Vec::new(),
        };
        let mut rows = Vec::new();
        for table in owned.iter().chain(match target {
            Purge::Table(table) => Some(table),
            _ => None,
        }) {
            rows.extend(self.documents_of_gone_rows(table)?);
        }
        let sources = match target {
            Purge::Page(page) => self.removed_under(page, &mut owned, &mut rows)?,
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
        let message = header(&action, false);
        let mut under = Vec::new();
        for table in owned.iter().cloned().map(Document::Table) {
            if self.held(&table)?.is_some() {
                under.push(table);
            }
        }
        under.extend(rows.iter().cloned());
        under.extend(comments.clone());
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
            Purge::Page(page) if sources.is_empty() && owned.is_empty() => {
                let mut scanned = vec![document.clone()];
                scanned.extend(comments.clone());
                let area = self.area_with(page)?;
                scanned.extend(area.map(Document::Area));
                scanned.push(Document::Workspace);
                Some(scanned)
            }
            _ => None::<Vec<Document>>,
        };
        let redact = self.redacting(target, &gone, &marks, scanned.as_deref())?;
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
        if !owned.is_empty() {
            let doc = self.doc(&Document::Workspace)?;
            for table in &owned {
                bury(doc, TABLES, table.as_str(), NAME)?;
            }
            touched.push(Document::Workspace);
        }
        if removed {
            let holders = tables.iter().cloned().map(Document::Table);
            let app = matches!(target, Purge::App(_)).then(|| document.clone());
            for holder in holders.chain(app) {
                for page in self.shown_on(&holder)? {
                    let within = Document::Page(page.clone());
                    let turns = match self.turned_views(&page) {
                        Err(Error::NotFound) => false,
                        turned => !turned?.0.is_empty(),
                    };
                    if gone.contains(&within) || !turns || !self.page_lives(&page)? {
                        continue;
                    }
                    self.settle_lost(&page)?;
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
        let forgotten = self.forgotten(candidates, &doomed, None)?;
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
            self.changes_of(kept, None, &mut changed, &mut index)?;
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
