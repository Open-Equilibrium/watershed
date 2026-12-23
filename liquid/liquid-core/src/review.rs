use std::collections::{HashMap, HashSet};

use automerge::{AutoCommit, ROOT, ReadDoc};

use crate::model::{self, BLOCKS, DELETED, PAGES, TEXT};
use crate::revision::Known;
use crate::revision_changes::{object, paths};

const ROWS: &str = "rows";
const CELLS: &str = "cells";
use crate::store::Store;
use crate::values::field_of;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Actor, BlockId, Document, Error, FieldId, Operation, Origin, PageId, RowId,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewState {
    ToReview,
    Kept(Actor),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub action: ActionId,
    pub at: i64,
    pub actor: Actor,
    pub title: String,
    pub pages: Vec<PageId>,
    pub tables: Vec<BlockId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReviewMarks {
    pub created: Option<ActionId>,
    pub blocks: Vec<(BlockId, ActionId)>,
    pub rows: Vec<(BlockId, RowId, ActionId)>,
    pub cells: Vec<(BlockId, RowId, FieldId, ActionId)>,
    pub removed: Vec<(BlockId, ActionId)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeReview {
    pub code: BlockId,
    pub action: ActionId,
    pub line: u32,
}

fn code_text(doc: &AutoCommit) -> String {
    model::child(doc, &ROOT, TEXT)
        .and_then(|text| doc.text(&text).ok())
        .unwrap_or_default()
}

fn changed_line(before: &str, after: &str) -> u32 {
    let lines = after.split('\n').count();
    let same = before
        .split('\n')
        .zip(after.split('\n'))
        .take_while(|(old, new)| old == new)
        .count();
    u32::try_from(same.min(lines.saturating_sub(1)) + 1).unwrap_or(u32::MAX)
}

pub fn by_agent(actor: &Actor) -> bool {
    match actor {
        Actor::Agent { .. } => true,
        Actor::App { caller, .. } => by_agent(caller),
        Actor::Person(_) | Actor::Automation(_) => false,
    }
}

pub fn reviewable(action: &Action) -> bool {
    !action.changes.is_empty() && awaits_review(action)
}

pub(crate) fn awaits_review(action: &Action) -> bool {
    by_agent(&action.actor)
        && action.approver.is_none()
        && matches!(
            action.operation,
            Operation::Mutation(_) | Operation::App { .. }
        )
}

pub fn settled(action: &Action) -> &[ActionId] {
    match &action.operation {
        Operation::Keep { kept } => kept,
        _ => &[],
    }
}

pub fn reverting<E>(
    action: &Action,
    mut load: impl FnMut(&ActionId) -> Result<Option<Action>, E>,
) -> Result<Vec<(ActionId, bool)>, E> {
    let Operation::Revert { reverted, .. } = &action.operation else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    let mut open: Vec<(ActionId, bool)> = reverted.iter().map(|id| (id.clone(), true)).collect();
    while let Some((id, hidden)) = open.pop() {
        match load(&id)? {
            Some(Action {
                operation: Operation::Revert { reverted, .. },
                ..
            }) => open.extend(reverted.into_iter().map(|id| (id, !hidden))),
            _ => found.push((id, hidden)),
        }
    }
    Ok(found)
}

impl<S: Store> Workspace<S> {
    pub fn to_review(&mut self) -> Result<Vec<Pending>, Error> {
        let titles = self.page_titles()?;
        let mut known = Known::default();
        let mut showing: HashMap<BlockId, Vec<PageId>> = HashMap::new();
        let mut pending = Vec::new();
        for action in self.store.reviews()? {
            let mut pages: Vec<PageId> = Vec::new();
            let mut tables: Vec<BlockId> = Vec::new();
            for (document, _) in &action.changes {
                let shown = match document {
                    Document::Page(page) => vec![page.clone()],
                    Document::Table(table) => match showing.get(table) {
                        Some(pages) => pages.clone(),
                        None => {
                            let pages = self.pages_showing(table)?;
                            showing.insert(table.clone(), pages.clone());
                            pages
                        }
                    },
                    _ => Vec::new(),
                };
                for page in shown {
                    if pages.contains(&page) {
                        continue;
                    }
                    if titles.contains_key(&page) {
                        pages.push(page);
                    } else if let Some(table) = self.live_row_page(&page)? {
                        pages.push(page);
                        if !tables.contains(&table) {
                            tables.push(table);
                        }
                    }
                }
            }
            pending.push(Pending {
                title: self.title(&action.operation, &titles, &mut known),
                action: action.id,
                at: action.at,
                actor: action.actor,
                pages,
                tables,
            });
        }
        Ok(pending)
    }

    fn pages_showing(&mut self, table: &BlockId) -> Result<Vec<PageId>, Error> {
        let mut views = match self.table_views(table) {
            Err(Error::NotFound) => return Ok(Vec::new()),
            views => views?,
        };
        views.extend(self.joined_views(table)?);
        Ok(views.into_iter().map(|(page, _)| page).collect())
    }

    pub fn review_marks(&mut self, page: &PageId) -> Result<ReviewMarks, Error> {
        let mut documents = self.page_documents(page)?;
        for view in self.views(page, 0, usize::MAX)? {
            for table in view.joined.iter().flat_map(|joined| &joined.tables) {
                let table = Document::Table(table.clone());
                if !documents.contains(&table) {
                    documents.push(table);
                }
            }
        }
        documents.push(Document::Area(self.area_of(page)?));
        let own = self
            .row_of(page)?
            .map(|(table, row)| (Document::Table(table), row))
            .filter(|(table, _)| !documents.contains(table));
        documents.extend(own.iter().map(|(table, _)| table.clone()));
        let mut marks = ReviewMarks::default();
        let mut seen: HashSet<(&str, String, String, String)> = HashSet::new();
        for action in self.store.reviews()? {
            for (document, hash) in &action.changes {
                if !documents.contains(document) {
                    continue;
                }
                let id = &action.id;
                let block_key =
                    |block: &str| ("block", block.to_string(), String::new(), String::new());
                if let Document::App(block) = document {
                    if seen.insert(block_key(block.as_str())) {
                        marks.blocks.push((block.clone(), id.clone()));
                    }
                    continue;
                }
                let doc = self.doc(document)?;
                let (_, paths) = paths(doc, hash);
                let added: HashSet<(&str, &str)> = paths
                    .iter()
                    .filter_map(|path| match path.as_slice() {
                        [blocks, table, rows, row] if blocks == BLOCKS && rows == ROWS => {
                            Some((table.as_str(), row.as_str()))
                        }
                        _ => None,
                    })
                    .collect();
                for path in &paths {
                    let path: Vec<&str> = path.iter().map(String::as_str).collect();
                    match (document, path.as_slice()) {
                        (Document::Area(_), [PAGES, created])
                            if *created == page.as_str() && marks.created.is_none() =>
                        {
                            marks.created = Some(id.clone());
                        }
                        (Document::Page(_), [BLOCKS, block, ..])
                            if seen.insert(block_key(block)) =>
                        {
                            marks.blocks.push((BlockId::stored(block), id.clone()));
                        }
                        (Document::Table(_), [BLOCKS, _, ROWS, row, ..])
                            if own.as_ref().is_some_and(|(table, own)| {
                                table == document && own.as_str() != *row
                            }) => {}
                        (Document::Table(_), [BLOCKS, table, ROWS, row, rest @ ..]) => {
                            let live = object(doc, &[BLOCKS, table, ROWS, row]).is_some();
                            let key = |kind, field: &str| {
                                (kind, table.to_string(), row.to_string(), field.to_string())
                            };
                            match rest {
                                [] | [DELETED] if !live => {
                                    if seen.insert(key("removed", "")) {
                                        marks.removed.push((BlockId::stored(table), id.clone()));
                                    }
                                }
                                [] => {
                                    if seen.insert(key("row", "")) {
                                        marks.rows.push((
                                            BlockId::stored(table),
                                            RowId::stored(row),
                                            id.clone(),
                                        ));
                                    }
                                }
                                [CELLS, field, ..]
                                    if !added.contains(&(*table, *row))
                                        && seen.insert(key("cell", field_of(field))) =>
                                {
                                    marks.cells.push((
                                        BlockId::stored(table),
                                        RowId::stored(row),
                                        FieldId::stored(field_of(field)),
                                        id.clone(),
                                    ));
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(marks)
    }

    pub fn code_reviews(&mut self) -> Result<Vec<CodeReview>, Error> {
        let mut found = Vec::new();
        for action in self.store.reviews()? {
            for (document, hash) in &action.changes {
                let Document::Code(code) = document else {
                    continue;
                };
                let doc = self.doc(document)?;
                let Some(change) = doc.get_change_by_hash(hash) else {
                    continue;
                };
                let deps = change.deps().to_vec();
                let before = code_text(&doc.fork_at(&deps)?);
                let after = code_text(&doc.fork_at([*hash])?);
                found.push(CodeReview {
                    code: code.clone(),
                    action: action.id.clone(),
                    line: changed_line(&before, &after),
                });
            }
        }
        Ok(found)
    }

    pub fn keep(&mut self, actor: &Actor, ids: &[ActionId]) -> Result<crate::Applied, Error> {
        let permission = self.permit(actor)?;
        let pending: HashSet<ActionId> = self
            .store
            .reviews()?
            .into_iter()
            .map(|action| action.id)
            .collect();
        let mut kept: Vec<ActionId> = Vec::new();
        for id in ids {
            if pending.contains(id) && !kept.contains(id) {
                kept.push(id.clone());
            }
        }
        if kept.is_empty() {
            return Err(Error::NoChange);
        }
        let id = ActionId::new()?;
        let action = Action {
            id: id.clone(),
            actor: actor.clone(),
            origin: Origin::Ui,
            permission,
            operation: Operation::Keep { kept },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            approver: None,
            quiet: false,
        };
        self.record(action, &[], Vec::new(), Vec::new())?;
        Ok(crate::Applied {
            action: id,
            created: None,
            changed: vec![crate::Changed::Reviews],
            ran: Vec::new(),
            left: crate::Left::default(),
        })
    }
}
