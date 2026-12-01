use std::collections::HashSet;

use automerge::legacy::OpType;
use automerge::transaction::{CommitOptions, Transactable};
use automerge::{AutoCommit, ROOT, ReadDoc, ScalarValue};

use crate::model::{self, AREAS, NAME, PAGES, TABLES};
use crate::source::SOURCES;
use crate::store::{Store, Write};
use crate::workspace::{Recorded, header};
use crate::workspace_index::removed as removed_index;
use crate::{
    Action, ActionId, Actor, Applied, AreaId, AttachmentId, BlockId, Changed, Document, Error,
    Found, Mutation, Operation, Origin, PageId, Permission, Purge, SourceId, Workspace, patch,
};

const PAGE: usize = 1_000;

fn kind(operation: &Operation) -> String {
    match operation {
        Operation::Mutation(mutation) => serde_json::to_value(mutation)
            .ok()
            .and_then(|value| value.as_object()?.keys().next().cloned())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

#[derive(Clone, Copy)]
enum Mention<'a> {
    Anywhere(&'a str),
    Page(&'a str),
}

fn mentions(operation: &Operation, mention: Mention) -> bool {
    let Operation::Mutation(mutation) = operation else {
        return false;
    };
    match mention {
        Mention::Anywhere(id) => {
            serde_json::to_string(mutation).is_ok_and(|text| text.contains(id))
        }
        Mention::Page(id) => serde_json::to_value(mutation).is_ok_and(|value| {
            value
                .as_object()
                .and_then(|fields| fields.values().next())
                .and_then(|fields| fields.get("page"))
                .and_then(|page| page.as_str())
                == Some(id)
        }),
    }
}

fn redacted(
    mut action: Action,
    gone: &[Document],
    marks: &[Mention],
    created: bool,
) -> Option<Action> {
    let touches = action
        .changes
        .iter()
        .any(|(document, _)| gone.contains(document));
    let names = marks.iter().any(|mark| mentions(&action.operation, *mark));
    if !touches && !names && !created {
        return None;
    }
    action
        .heads
        .retain(|(document, _)| !gone.contains(document));
    if matches!(action.operation, Operation::Mutation(_)) {
        action
            .changes
            .retain(|(document, _)| !gone.contains(document));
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
                && wanted.is_none_or(|wanted| wanted.contains(&id))
            {
                found.insert(id);
            }
        }
    }
    found
}

fn keys(doc: &AutoCommit, map: &str) -> Vec<String> {
    model::child(doc, &ROOT, map).map_or_else(Vec::new, |top| {
        doc.map_range(&top, ..)
            .map(|item| item.key.to_string())
            .collect()
    })
}

impl<S: Store> Workspace<S> {
    fn documents(&mut self) -> Result<Vec<Document>, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let tables = keys(workspace, TABLES);
        let areas = keys(workspace, AREAS);
        let mut documents = vec![Document::Workspace];
        for area in areas {
            let area = Document::Area(AreaId::stored(&area));
            let pages = keys(self.doc(&area)?, PAGES);
            documents.push(area);
            documents.extend(
                pages
                    .iter()
                    .map(|page| Document::Page(PageId::stored(page))),
            );
        }
        documents.extend(
            tables
                .iter()
                .map(|table| Document::Table(BlockId::stored(table))),
        );
        Ok(documents)
    }

    pub fn forget_unused(&mut self, attachments: Vec<AttachmentId>) -> Result<(), Error> {
        for write in self.forgotten(attachments.into_iter().collect(), None)? {
            if let Write::Forget { attachment } = write {
                self.store.forget(&attachment)?;
            }
        }
        Ok(())
    }

    fn forgotten(
        &mut self,
        candidates: HashSet<AttachmentId>,
        gone: Option<&Document>,
    ) -> Result<Vec<Write>, Error> {
        let mut unused = candidates;
        for document in self.documents()? {
            if unused.is_empty() {
                break;
            }
            if Some(&document) == gone {
                continue;
            }
            let doc = match self.doc(&document) {
                Ok(doc) => doc,
                Err(Error::NotFound) => continue,
                Err(error) => return Err(error),
            };
            for used in attachments(doc, Some(&unused)) {
                unused.remove(&used);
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
            )
        ) {
            return Ok(false);
        }
        for (document, hash) in &action.changes {
            let doc = self.doc(document)?;
            let Some(change) = doc.get_change_by_hash(hash) else {
                continue;
            };
            let deps = change.deps().to_vec();
            if patch::touched(&doc.diff(&deps, &[*hash]))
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
        let purged = self.purging(actor, target);
        if purged.is_err() {
            self.rollback();
            let document = match target {
                Purge::Page(page) => Document::Page(page.clone()),
                Purge::Table(table) => Document::Table(table.clone()),
                Purge::Source(source) => Document::Source(source.clone()),
            };
            self.docs.remove(&document);
        }
        purged
    }

    fn removed_under(&mut self, page: &PageId) -> Result<Vec<SourceId>, Error> {
        if self.area_of(page).is_ok() {
            return Ok(Vec::new());
        }
        let Some((area, _)) = self.any_page(page) else {
            return Ok(Vec::new());
        };
        let doc = self.doc(&Document::Area(area))?;
        let pages = model::placements(doc, PAGES);
        let mut under = vec![page.as_str().to_string()];
        let mut at = 0;
        while let Some(parent) = under.get(at).cloned() {
            at += 1;
            under.extend(
                pages
                    .iter()
                    .filter(|(_, up, _)| up.as_deref() == Some(parent.as_str()))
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

    fn purging(&mut self, actor: &Actor, target: &Purge) -> Result<Applied, Error> {
        let (document, removed) = match target {
            Purge::Page(page) => {
                self.doc(&Document::Page(page.clone()))?;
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
        };
        let sources = match target {
            Purge::Page(page) => self.removed_under(page)?,
            Purge::Source(source) => vec![source.clone()],
            Purge::Table(_) => Vec::new(),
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
        };
        let message = header(&action);
        let candidates = attachments(self.doc(&document)?, None);
        let mut recorded = Recorded::default();
        let mut marks = match target {
            Purge::Table(table) if removed => vec![Mention::Anywhere(table.as_str())],
            Purge::Table(_) | Purge::Source(_) => Vec::new(),
            Purge::Page(page) => vec![Mention::Page(page.as_str())],
        };
        marks.extend(
            sources
                .iter()
                .map(|source| Mention::Anywhere(source.as_str())),
        );
        let scanned = match target {
            Purge::Table(_) if !removed => Some(vec![document.clone()]),
            Purge::Page(page) if sources.is_empty() => {
                let mut scanned = vec![document.clone()];
                scanned.extend(self.any_page(page).map(|(area, _)| Document::Area(area)));
                Some(scanned)
            }
            _ => None,
        };
        let mut gone = vec![document.clone()];
        gone.extend(
            sources
                .iter()
                .map(|source| Document::Source(source.clone())),
        );
        let mut rebuilt = Vec::new();
        let mut touched = Vec::new();
        let mut doomed = Vec::new();
        match target {
            Purge::Page(_) => rebuilt.push(document.clone()),
            Purge::Table(table) if removed => {
                let doc = self.doc(&Document::Workspace)?;
                let map = model::child(doc, &ROOT, TABLES).ok_or(Error::NotFound)?;
                let entry = model::child(doc, &map, table.as_str()).ok_or(Error::NotFound)?;
                doc.put(&entry, NAME, "")?;
                touched.push(Document::Workspace);
                doomed.push(document.clone());
            }
            Purge::Table(_) => rebuilt.push(document.clone()),
            Purge::Source(_) => {}
        }
        for source in &sources {
            self.store.locate(source, None)?;
            doomed.push(Document::Source(source.clone()));
        }
        for gone in doomed {
            recorded.writes.push(Write::Remove {
                document: gone.clone(),
            });
            recorded.dropped.push(gone.clone());
            self.docs.remove(&gone);
        }
        for kept in rebuilt {
            let mut fresh = model::document(&self.device);
            let doc = self.doc(&kept)?;
            patch::rebuild(doc, &mut fresh)?;
            let options = CommitOptions::default().with_message(message.clone());
            let made = fresh.commit_with(options).ok_or(Error::NoChange)?;
            let snapshot = fresh.save();
            let bytes = snapshot.len();
            action.changes.push((kept.clone(), made));
            recorded.writes.push(Write::Replace {
                document: kept.clone(),
                snapshot,
            });
            recorded.dropped.push(kept.clone());
            if let Some(loaded) = self.docs.get_mut(&kept) {
                loaded.doc = fresh;
                loaded.chunks = 1;
                loaded.bytes = bytes;
                loaded.order = None;
                loaded.databases.clear();
            }
        }
        let mut redact: Vec<Action> = Vec::new();
        let mut before: Option<ActionId> = None;
        loop {
            let listed = match &scanned {
                None => self.store.history(before.as_ref(), PAGE)?,
                Some(scanned) => self.store.history_of(scanned, before.as_ref(), PAGE)?,
            };
            let Some(last) = listed.last() else {
                break;
            };
            before = Some(last.id.clone());
            for kept in listed {
                let created = match target {
                    Purge::Page(page) => self.creates(&kept, page)?,
                    Purge::Table(_) | Purge::Source(_) => false,
                };
                redact.extend(redacted(kept, &gone, &marks, created));
            }
        }
        recorded.redact = redact;
        let forgotten = self.forgotten(candidates, removed.then_some(&document))?;
        recorded.writes.extend(forgotten);
        let mut changed = Vec::new();
        let mut index = Vec::new();
        if let Purge::Page(page) = target {
            index.extend(self.unindexed_page(page)?);
        }
        let shown: Vec<Document> = action
            .changes
            .iter()
            .map(|(kept, _)| kept.clone())
            .chain(touched.iter().cloned())
            .collect();
        for kept in &shown {
            self.changes_of(kept, &mut changed, &mut index)?;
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
        self.record_with(action, &touched, Vec::new(), index, recorded)?;
        changed.dedup();
        Ok(Applied {
            action: id,
            created: None,
            changed,
            ran: Vec::new(),
        })
    }
}
