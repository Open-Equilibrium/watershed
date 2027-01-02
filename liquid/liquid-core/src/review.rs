use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use automerge::{AutoCommit, ChangeHash, ROOT, ReadDoc};

use crate::database::{CELLS, FIELDS, OPTIONS, ROWS};
use crate::model::{self, BLOCKS, DELETED, NAME, PAGES, SORT, TEXT, VIEWS};
use crate::mutation::At;
use crate::review_text::TouchedIn;
use crate::review_work::shown_by;
use crate::revision::{Known, undone};
use crate::revision_changes::{object, places};
use crate::store::Store;
use crate::values::field_of;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Actor, BlockId, Document, Error, FieldId, Operation, OptionId, Origin,
    PageId, RowId,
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
    pub fields: Vec<FieldMark>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FieldMark {
    pub table: BlockId,
    pub field: FieldId,
    pub option: Option<OptionId>,
    pub action: ActionId,
    pub added: bool,
    pub renamed_from: Option<String>,
}

impl FieldMark {
    pub(crate) fn path(&self) -> Vec<&str> {
        let field = [BLOCKS, self.table.as_str(), FIELDS, self.field.as_str()];
        let option = self.option.iter();
        field
            .into_iter()
            .chain(option.flat_map(|option| [OPTIONS, option.as_str()]))
            .collect()
    }

    pub(crate) fn is_live(&self, doc: &AutoCommit) -> bool {
        object(doc, &self.path()).is_some()
    }
}

impl ReviewMarks {
    fn mark_field(&mut self, mark: FieldMark) {
        let same = |known: &&mut FieldMark| {
            known.table == mark.table && known.field == mark.field && known.option == mark.option
        };
        match self.fields.iter_mut().find(same) {
            Some(known) => {
                known.added |= mark.added;
                known.renamed_from = mark.renamed_from.or(known.renamed_from.take());
            }
            None => self.fields.push(mark),
        }
    }
}

pub(crate) fn field_marks(
    doc: &AutoCommit,
    change: (&[ChangeHash], &ActionId),
    paths: &[Vec<String>],
) -> Vec<FieldMark> {
    let paths: Vec<Vec<&str>> = paths
        .iter()
        .map(|path| path.iter().map(String::as_str).collect())
        .collect();
    let made: HashSet<&[&str]> = paths.iter().map(Vec::as_slice).collect();
    let mut marks = ReviewMarks::default();
    for path in &paths {
        let inner = path.len() > 4 && made.contains(&path[..4]);
        if matches!(path.as_slice(), [BLOCKS, _, FIELDS, _, ..])
            && !made.contains(&path[..2])
            && !inner
        {
            let mark = field_mark(doc, change, path);
            mark.into_iter().for_each(|mark| marks.mark_field(mark));
        }
    }
    marks.fields
}

fn field_mark(
    doc: &AutoCommit,
    (before, action): (&[ChangeHash], &ActionId),
    path: &[&str],
) -> Option<FieldMark> {
    let [_, table, _, field, rest @ ..] = path else {
        return None;
    };
    let (option, rest) = match rest {
        [OPTIONS] => return None,
        [OPTIONS, option, rest @ ..] => (Some(OptionId::stored(option)), rest),
        rest => (None, rest),
    };
    if matches!(rest, [SORT] | [DELETED]) {
        return None;
    }
    let old = match rest {
        [NAME] => {
            let steps = path[..path.len() - 1].iter();
            let entry = steps.copied().try_fold(ROOT, |object, key| {
                let (_, next) = doc.get_at(object, key, before).ok()??;
                Some(next)
            });
            entry.and_then(|entry| doc.get_at(entry, NAME, before).ok()?)
        }
        _ => None,
    };
    Some(FieldMark {
        table: BlockId::stored(table),
        field: FieldId::stored(field),
        option,
        action: action.clone(),
        added: rest.is_empty(),
        renamed_from: old.and_then(|(name, _)| name.as_str().map(str::to_owned)),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeReview {
    pub code: BlockId,
    pub action: ActionId,
    pub line: u32,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Touch {
    Page(PageId),
    Block(BlockId),
    View(String),
    Row(BlockId, RowId),
    Deleted(BlockId, RowId),
    Cell(BlockId, RowId, FieldId),
    Field(FieldMark),
}

impl Touch {
    fn of(document: &Document, path: &[String]) -> Option<Self> {
        let path: Vec<&str> = path.iter().map(String::as_str).collect();
        match (document, path.as_slice()) {
            (Document::App(block), _) => Some(Self::Block(block.clone())),
            (Document::Area(_), [PAGES, page]) => Some(Self::Page(PageId::stored(page))),
            (Document::Page(_), [BLOCKS, block, ..]) => Some(Self::Block(BlockId::stored(block))),
            (Document::Page(_), [VIEWS, view, ..]) => Some(Self::View((*view).to_owned())),
            (Document::Table(_), [BLOCKS, table, ROWS, row, rest @ ..]) => {
                let (table, row) = (BlockId::stored(table), RowId::stored(row));
                match rest {
                    [] => Some(Self::Row(table, row)),
                    [DELETED] => Some(Self::Deleted(table, row)),
                    [CELLS, field, ..] => {
                        let field = FieldId::stored(field_of(field));
                        Some(Self::Cell(table, row, field))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

fn touches(
    doc: &AutoCommit,
    document: &Document,
    (change, action): (&Compared, &ActionId),
) -> Vec<Touch> {
    let Compared { before, paths } = change;
    let mut seen = HashSet::new();
    let mut found: Vec<Touch> = paths
        .iter()
        .filter_map(|path| Touch::of(document, path))
        .filter(|touch| seen.insert(touch.clone()))
        .collect();
    found.retain(|touch| match touch {
        Touch::Cell(table, row, _) => !seen.contains(&Touch::Row(table.clone(), row.clone())),
        _ => true,
    });
    if matches!(document, Document::Table(_)) {
        let marks = field_marks(doc, (before, action), paths);
        found.extend(marks.into_iter().map(Touch::Field));
    }
    found
}

pub(crate) struct Compared {
    pub(crate) before: Vec<ChangeHash>,
    pub(crate) paths: Vec<Vec<String>>,
}

#[derive(Default)]
pub struct ReviewCursor(Arc<()>);

#[derive(Default)]
pub(crate) struct Reviewed {
    cursor: ReviewCursor,
    added: VecDeque<(ReviewCursor, ActionId)>,
    row_titles: HashSet<BlockId>,
    actions: HashMap<ActionId, Arc<Action>>,
    pub(crate) compared: HashMap<ChangeHash, Arc<Compared>>,
    touches: HashMap<ChangeHash, Arc<Vec<Touch>>>,
    pub(crate) texts: HashMap<ChangeHash, Option<Arc<TouchedIn>>>,
    lines: HashMap<ChangeHash, u32>,
}

impl Reviewed {
    pub(crate) fn recorded(&mut self, action: &Action) {
        use crate::Mutation::*;
        if action
            .changes
            .iter()
            .any(|(doc, _)| matches!(doc, Document::Table(id) if self.row_titles.contains(id)))
        {
            self.invalidate();
            return;
        }
        match &action.operation {
            Operation::Mutation(
                AddSection { .. }
                | EditSection { .. }
                | EditText { .. }
                | BreakSection { .. }
                | JoinSection { .. }
                | SetCodeText { .. }
                | AddRow { .. }
                | AddRows { .. }
                | AddViewRow { .. }
                | SetCell { .. }
                | SetCells { .. }
                | SetFirstCell { .. }
                | ChangeValues { .. }
                | AllowAgentGrant { .. }
                | RequestAgentGrant { .. }
                | DenyAgentGrant { .. }
                | RevokeAgentGrant { .. },
            ) => {
                if reviewable(action) {
                    self.added
                        .push_front((std::mem::take(&mut self.cursor), action.id.clone()));
                    self.added.truncate(256);
                }
            }
            _ => self.invalidate(),
        }
    }

    pub(crate) fn invalidate(&mut self) {
        self.cursor = ReviewCursor::default();
        self.added.clear();
        self.row_titles.clear();
    }

    fn keep_only(&mut self, pending: &[ActionId]) {
        let pending: HashSet<&ActionId> = pending.iter().collect();
        self.actions.retain(|id, _| pending.contains(id));
        let changes: HashSet<&ChangeHash> = self
            .actions
            .values()
            .flat_map(|action| action.changes.iter().map(|(_, hash)| hash))
            .collect();
        self.compared.retain(|hash, _| changes.contains(hash));
        self.touches.retain(|hash, _| changes.contains(hash));
        self.texts.retain(|hash, _| changes.contains(hash));
        self.lines.retain(|hash, _| changes.contains(hash));
    }
}

fn code_text(doc: &AutoCommit, heads: &[ChangeHash]) -> String {
    let text = doc.get_at(ROOT, TEXT, heads).ok().flatten();
    text.and_then(|(_, text)| doc.text_at(&text, heads).ok())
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

pub(crate) fn awaits_review(action: &Action) -> bool {
    by_agent(&action.actor)
        && action.approver.is_none()
        && match &action.operation {
            Operation::Mutation(mutation) => !matches!(mutation.at(), At::Comment(_)),
            Operation::App { .. } => true,
            _ => false,
        }
}

pub fn reviewable(action: &Action) -> bool {
    awaits_review(action) && !action.changes.is_empty()
}

fn whole(action: &Action) -> bool {
    let held = |document| action.heads.iter().any(|(known, _)| known == document);
    action.changes.iter().all(|(document, _)| held(document))
}

pub fn settled<'a>(
    action: &'a Action,
    redacted: &'a [Action],
) -> impl Iterator<Item = &'a ActionId> {
    let kept: &[ActionId] = match &action.operation {
        Operation::Keep { kept } => kept,
        _ => &[],
    };
    let gone = redacted
        .iter()
        .filter(|action| !reviewable(action) || !whole(action));
    gone.map(|action| &action.id).chain(kept)
}

pub fn targets(action: &Action) -> &[ActionId] {
    match &action.operation {
        Operation::Revert { reverted, .. } => reverted,
        Operation::Run {
            run: Some(first), ..
        } => std::slice::from_ref(first),
        Operation::Keep { kept } => kept,
        _ => {
            let turn = action.turn.as_ref().and_then(|turn| turn.first.as_ref());
            turn.map_or(&[], std::slice::from_ref)
        }
    }
}

pub fn reverting<E>(
    action: &Action,
    mut load: impl FnMut(&ActionId) -> Result<Option<Action>, E>,
    targeting: impl FnOnce(&[ActionId]) -> Result<Vec<Action>, E>,
) -> Result<Vec<(ActionId, bool)>, E> {
    let Operation::Revert { reverted, .. } = &action.operation else {
        return Ok(Vec::new());
    };
    let (mut found, mut seen) = (Vec::new(), HashSet::new());
    let mut open = reverted.clone();
    while let Some(id) = open.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        match load(&id)? {
            Some(Action {
                operation: Operation::Revert { reverted, .. },
                ..
            }) => open.extend(reverted),
            _ => found.push(id),
        }
    }
    let undone = undone(&targeting(&found)?);
    let hidden = found.into_iter().map(|id| {
        let hidden = undone.contains(&id);
        (id, hidden)
    });
    Ok(hidden.collect())
}

impl<S: Store> Workspace<S> {
    pub(crate) fn pending(&mut self) -> Result<Vec<Arc<Action>>, Error> {
        let ids = self.store.review_ids()?;
        let mut unread = ids.clone();
        unread.retain(|id| !self.reviewed.actions.contains_key(id));
        if !unread.is_empty() {
            let read = self.store.actions(&unread)?.into_iter();
            self.reviewed
                .actions
                .extend(read.map(|action| (action.id.clone(), Arc::new(action))));
        }
        let changes = self.reviewed.actions.values();
        let changes: usize = changes.map(|action| action.changes.len()).sum();
        if self.reviewed.actions.len() > ids.len() || self.reviewed.compared.len() > changes {
            self.reviewed.keep_only(&ids);
        }
        let actions = &self.reviewed.actions;
        Ok(ids
            .iter()
            .filter_map(|id| actions.get(id).cloned())
            .collect())
    }

    pub(crate) fn compared(
        &mut self,
        document: &Document,
        hash: &ChangeHash,
    ) -> Result<Arc<Compared>, Error> {
        if let Some(known) = self.reviewed.compared.get(hash) {
            return Ok(known.clone());
        }
        let (before, paths) = places(self.doc(document)?, hash);
        let found = Arc::new(Compared { before, paths });
        self.reviewed.compared.insert(*hash, found.clone());
        Ok(found)
    }

    fn touched(
        &mut self,
        document: &Document,
        (hash, action): (&ChangeHash, &ActionId),
    ) -> Result<Arc<Vec<Touch>>, Error> {
        let doc = self.doc(document)?;
        if doc.get_change_meta_by_hash(hash).is_none() {
            return Ok(Arc::default());
        }
        if let Some(known) = self.reviewed.touches.get(hash) {
            return Ok(known.clone());
        }
        let change = self.compared(document, hash)?;
        let found = Arc::new(touches(self.doc(document)?, document, (&change, action)));
        self.reviewed.touches.insert(*hash, found.clone());
        Ok(found)
    }

    pub fn to_review(&mut self) -> Result<Vec<Pending>, Error> {
        let actions = self.pending()?;
        self.describe_pending(actions)
    }

    pub fn reviews_since(
        &mut self,
        cursor: &mut ReviewCursor,
    ) -> Result<(bool, Vec<Pending>), Error> {
        if Arc::ptr_eq(&cursor.0, &self.reviewed.cursor.0) {
            return Ok((true, Vec::new()));
        }
        let added = &self.reviewed.added;
        let end = added
            .iter()
            .position(|(before, _)| Arc::ptr_eq(&cursor.0, &before.0));
        let items = if let Some(end) = end {
            let ids: Vec<_> = added
                .iter()
                .take(end + 1)
                .map(|(_, id)| id.clone())
                .collect();
            let actions = self.store.actions(&ids)?;
            self.describe_pending(actions.into_iter().map(Arc::new).collect())?
        } else {
            self.to_review()?
        };
        self.reviewed
            .row_titles
            .extend(items.iter().flat_map(|item| item.tables.iter().cloned()));
        cursor.0 = self.reviewed.cursor.0.clone();
        Ok((end.is_some(), items))
    }

    fn describe_pending(&mut self, actions: Vec<Arc<Action>>) -> Result<Vec<Pending>, Error> {
        let titles = self.page_titles()?;
        let mut known = Known::default();
        let mut pending = Vec::new();
        let mut showing: HashMap<BlockId, Vec<PageId>> = HashMap::new();
        for action in actions {
            let mut pages: Vec<PageId> = Vec::new();
            let mut tables: Vec<BlockId> = Vec::new();
            for (document, _) in &action.changes {
                let shown: &[PageId] = match document {
                    Document::Page(page) => std::slice::from_ref(page),
                    Document::Table(table) => {
                        if !showing.contains_key(table) {
                            let pages = self.pages_showing(table)?;
                            showing.insert(table.clone(), pages);
                        }
                        &showing[table]
                    }
                    Document::App(app) => {
                        if !showing.contains_key(app) {
                            let views = match self.app_views(app) {
                                Err(Error::NotFound) => Vec::new(),
                                views => views?,
                            };
                            let pages = views.into_iter().map(|(_, page)| page).collect();
                            showing.insert(app.clone(), pages);
                        }
                        &showing[app]
                    }
                    _ => &[],
                };
                for page in shown {
                    if pages.contains(page) {
                        continue;
                    }
                    if titles.contains_key(page) {
                        pages.push(page.clone());
                    } else if let Some(table) = self.live_row_page(page)? {
                        pages.push(page.clone());
                        if !tables.contains(&table) {
                            tables.push(table);
                        }
                    }
                }
            }
            pending.push(Pending {
                title: self.title(
                    &crate::Permission::Owner,
                    &action.operation,
                    &titles,
                    &mut known,
                ),
                action: action.id.clone(),
                at: action.at,
                actor: action.actor.clone(),
                pages,
                tables,
            });
        }
        Ok(pending)
    }

    pub(crate) fn pages_showing(&mut self, table: &BlockId) -> Result<Vec<PageId>, Error> {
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
        let mut seen: HashSet<Touch> = HashSet::new();
        for action in self.pending()? {
            for (document, hash) in &action.changes {
                if !documents.contains(document) {
                    continue;
                }
                if self.held(document)?.is_none() {
                    continue;
                }
                let touched = self.touched(document, (hash, &action.id))?;
                let doc = self.doc(document)?;
                for touch in touched.iter() {
                    let elsewhere = |row: &RowId| {
                        own.as_ref()
                            .is_some_and(|(table, own)| table == document && own != row)
                    };
                    let live = |table: &BlockId, row: &RowId| {
                        object(doc, &[BLOCKS, table.as_str(), ROWS, row.as_str()]).is_some()
                    };
                    let id = action.id.clone();
                    match touch {
                        Touch::Page(created) => {
                            if created == page && marks.created.is_none() {
                                marks.created = Some(id);
                            }
                        }
                        Touch::Block(block) => {
                            if seen.insert(touch.clone()) {
                                marks.blocks.push((block.clone(), id));
                            }
                        }
                        Touch::View(view) => {
                            let path = [VIEWS.to_owned(), view.clone()];
                            let live = model::live(doc, VIEWS, view);
                            let shown = live.and_then(|_| shown_by(doc, document, &path));
                            let block = shown.map(|(shown, path)| match shown {
                                Document::Table(block) | Document::App(block) => block,
                                _ => BlockId::stored(&path[1]),
                            });
                            if let Some(block) = block
                                && seen.insert(Touch::Block(block.clone()))
                            {
                                marks.blocks.push((block, id));
                            }
                        }
                        Touch::Field(mark) => {
                            let added = own.as_ref().is_some_and(|(table, _)| table == document);
                            if !added && mark.is_live(doc) {
                                marks.mark_field(mark.clone());
                            }
                        }
                        Touch::Row(_, row) | Touch::Deleted(_, row) | Touch::Cell(_, row, _)
                            if elsewhere(row) => {}
                        Touch::Row(table, row) | Touch::Deleted(table, row) => {
                            let whole = Touch::Row(table.clone(), row.clone());
                            if seen.contains(&whole) {
                                continue;
                            }
                            if !live(table, row) {
                                marks.removed.push((table.clone(), id));
                            } else if *touch == whole {
                                marks.rows.push((table.clone(), row.clone(), id));
                            } else {
                                continue;
                            }
                            seen.insert(whole);
                        }
                        Touch::Cell(table, row, field) => {
                            if seen.insert(touch.clone()) {
                                let cell = (table.clone(), row.clone(), field.clone(), id);
                                marks.cells.push(cell);
                            }
                        }
                    }
                }
            }
        }
        Ok(marks)
    }

    pub fn code_reviews(&mut self) -> Result<Vec<CodeReview>, Error> {
        let mut found = Vec::new();
        for action in self.pending()? {
            for (document, hash) in &action.changes {
                let Document::Code(code) = document else {
                    continue;
                };
                let known = self.reviewed.lines.get(hash).copied();
                let doc = self.doc(document)?;
                let Some(change) = doc.get_change_meta_by_hash(hash) else {
                    continue;
                };
                let line = match known {
                    Some(line) => line,
                    None => {
                        let deps = change.deps.to_vec();
                        changed_line(&code_text(doc, &deps), &code_text(doc, &[*hash]))
                    }
                };
                self.reviewed.lines.insert(*hash, line);
                found.push(CodeReview {
                    code: code.clone(),
                    action: action.id.clone(),
                    line,
                });
            }
        }
        Ok(found)
    }

    pub fn keep(&mut self, actor: &Actor, ids: &[ActionId]) -> Result<crate::Applied, Error> {
        let permission = self.permit(actor)?;
        let pending: HashSet<ActionId> = self.store.review_ids()?.into_iter().collect();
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
            began: None,
            approver: None,
            quiet: false,
            turn: None,
        };
        let mut changed = vec![crate::Changed::Reviews];
        self.record(action, &[], Vec::new(), Vec::new(), &mut changed)?;
        Ok(crate::Applied::new(id, changed))
    }
}
