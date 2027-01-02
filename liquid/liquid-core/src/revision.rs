use std::collections::{HashMap, HashSet};

use automerge::legacy::Key;
use automerge::transaction::Transactable;

use crate::agent_turn::{EntryTurn, turn_of};
use crate::ai_mark::beside_cell;
use crate::database::{CELLS, Indexed, ROWS};
use crate::import_write::imported_into;
use crate::model::{self, AREA, AREAS, BLOCK, BLOCKS, DELETED, PAGES, SORT, TABLES, TEXT, VIEWS};
use crate::mutation::Cells;
use crate::patch::is_mark_key;
use crate::revision_changes::{Reading, written_within};
use crate::revision_undo::{carrier, reverters};
use crate::row_move::RowAt;
use crate::row_move_offer::moved_fields;
use crate::run_history::{group_of, nameless_filled, parts_of, run_of};
use crate::source::SOURCES;
use crate::store::Store;
use crate::told_name::{ToldName, fields_later, quoted};
use crate::values::field_of;
use crate::workspace::Workspace;
use crate::workspace_index::{page_entry, row_key, table_entry, unindexed};
use crate::{
    Action, ActionId, Actor, BlockId, BlockKind, Changed, Document, Error, FieldId, IndexWrite,
    Mutation, Operation, Origin, PageId, Permission, Place, Purge, RevertKind, RowId, SourceId,
    View,
};

pub const TYPING_PAUSE_MS: i64 = 3_000;

const STEP_PAUSE_MS: i64 = 1_000;

pub(crate) const STEP_WORDS: usize = 20;

pub(crate) const HISTORY_BATCH: usize = 1_000;

const FIRST_BATCH: usize = 64;

const REVERTS_NAMED: usize = 32;

const FIELDS_NAMED: usize = 3;

fn rows_set(
    table: &BlockId,
    sets: &[(Vec<RowId>, Cells)],
    placed: Option<&(Vec<RowId>, Place<RowId>)>,
) -> String {
    let set = sets.iter().flat_map(|(rows, _)| rows);
    let rows: HashSet<&RowId> = match sets.is_empty() {
        true => placed.iter().flat_map(|(rows, _)| rows).collect(),
        false => set.collect(),
    };
    let rows = match rows.len() {
        1 => "a row".to_owned(),
        rows => format!("{rows} rows"),
    };
    let mut fields: Vec<FieldId> = Vec::new();
    for (field, _) in sets.iter().flat_map(|(_, cells)| cells) {
        if !fields.contains(field) {
            fields.push(field.clone());
        }
    }
    let of = ToldName::Table(table.clone()).later();
    match fields.len() {
        0 => format!("Moved {rows} of {of}"),
        1..=FIELDS_NAMED => format!("Set {} on {rows} of {of}", fields_later(table, &fields)),
        _ => format!("Changed {rows} of {of}"),
    }
}

#[derive(Default)]
pub(crate) struct Known<'a> {
    actions: Option<&'a HashMap<ActionId, Action>>,
    older: HashMap<ActionId, Option<Action>>,
    pub(crate) made: HashMap<PageId, String>,
    counts: bool,
}

impl<'a> Known<'a> {
    pub(crate) fn of(actions: &'a HashMap<ActionId, Action>) -> Self {
        Self {
            actions: Some(actions),
            counts: false,
            older: HashMap::new(),
            made: HashMap::new(),
        }
    }
}

pub(crate) fn batch_after(read: usize) -> usize {
    read.clamp(FIRST_BATCH, HISTORY_BATCH)
}

pub(crate) enum Part {
    Texts(Vec<BlockId>),
    Rows {
        rows: Vec<RowId>,
        named: bool,
        read: std::cell::Cell<Option<(usize, usize, u64)>>,
    },
    Entries(HashSet<String>),
    Whole(std::cell::Cell<Option<usize>>),
}

pub(crate) type Parts = HashMap<Document, Part>;

#[derive(Default)]
pub(crate) struct Listed {
    ids: HashSet<(crate::Found, String)>,
    pages: HashMap<PageId, Option<BlockId>>,
}

impl Listed {
    fn page(&mut self, page: PageId, table: Option<&BlockId>) {
        self.ids.insert((crate::Found::Page, page.to_string()));
        self.pages.insert(page, table.cloned());
    }

    fn without<'a>(&'a self, other: &'a Self) -> impl Iterator<Item = &'a PageId> {
        let pages = self.pages.keys();
        pages.filter(|page| !other.pages.contains_key(*page))
    }

    fn holds_anew(&self, page: &PageId, before: &Self) -> bool {
        let written = (crate::Found::Page, page.to_string());
        let stays = before.ids.contains(&written) && before.pages.get(page) == self.pages.get(page);
        self.ids.contains(&written) && !stays
    }

    fn row(&mut self, table: &BlockId, row: &Indexed) {
        let key = row_key(table, &row.id);
        self.ids.insert((crate::Found::Row, key));
        if row.written {
            self.page(row.page_in(table), Some(table));
        } else {
            self.pages.insert(row.page_in(table), Some(table.clone()));
        }
    }
}

pub(crate) fn holds(part: Option<&Part>, id: &str) -> bool {
    match part {
        Some(Part::Entries(ids)) => ids.contains(id),
        _ => true,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryQuery {
    pub page: Option<PageId>,
    pub actor: Option<Actor>,
    pub origin: Option<Origin>,
    pub before: Option<ActionId>,
    pub block: Option<BlockId>,
    pub agents: bool,
    pub to_review: bool,
    pub limit: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub actions: Vec<ActionId>,
    pub cursor: ActionId,
    pub at: i64,
    pub actor: Actor,
    pub approver: Option<Actor>,
    pub quiet: bool,
    pub origin: Origin,
    pub permission: Permission,
    pub title: String,
    pub page: Option<PageId>,
    pub undone: bool,
    pub revertable: bool,
    pub purged: bool,
    pub deleted_table: Option<BlockId>,
    pub deleted_page: Option<PageId>,
    pub deleted_source: Option<SourceId>,
    pub review: Option<crate::ReviewState>,
    pub skipped: Vec<crate::SkippedStep>,
    pub stopped: Option<String>,
    pub turn: Option<EntryTurn>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entries {
    pub entries: Vec<Entry>,
    pub more: bool,
}

#[derive(Clone)]
pub(crate) struct RowPage {
    pub(crate) places: Vec<RowAt>,
    pub(crate) text: Vec<Document>,
}

enum Own<'a> {
    Row(RowPage),
    Title(&'a PageId, Vec<Document>),
}

fn changes_any(action: &Action, documents: &[Document]) -> bool {
    let mut changes = action.changes.iter();
    changes.any(|(document, _)| documents.contains(document))
}

#[derive(PartialEq)]
enum Typing<'a> {
    Text(&'a BlockId),
    Table(&'a BlockId),
    Page(&'a PageId),
    View(&'a PageId, &'a crate::ViewId),
    Source(&'a SourceId),
    Workspace,
}

fn typing(action: &Action) -> Option<Typing<'_>> {
    match &action.operation {
        Operation::Mutation(
            Mutation::EditText { block, .. } | Mutation::SetCodeText { code: block, .. },
        ) => Some(Typing::Text(block)),
        Operation::Mutation(Mutation::EditSection { block, edits, .. })
            if edits.iter().all(crate::SectionEdit::typing) =>
        {
            Some(Typing::Text(block))
        }
        Operation::Mutation(change)
            if action.origin == Origin::Ui && matches!(action.actor, Actor::Person(_)) =>
        {
            match change {
                Mutation::RenameDatabase { block, .. } => Some(Typing::Table(block)),
                Mutation::RenamePage { page, .. } => Some(Typing::Page(page)),
                Mutation::RenameView { page, view, .. } => Some(Typing::View(page, view)),
                Mutation::RenameSource { source, .. } => Some(Typing::Source(source)),
                Mutation::RenameWorkspace { .. } => Some(Typing::Workspace),
                _ => None,
            }
        }
        _ => None,
    }
}

pub(crate) fn together(newer: &Action, older: &Action) -> bool {
    newer.actor == older.actor
        && typing(newer).is_some()
        && typing(newer) == typing(older)
        && newer.started() - older.at <= TYPING_PAUSE_MS
}

pub(crate) fn joins(newer: &Action, older: &Action, turns: bool) -> bool {
    together(newer, older) && (!turns || turn_of(newer) == turn_of(older))
}

fn typed(action: &Action) -> String {
    match &action.operation {
        Operation::Mutation(Mutation::EditSection { edits, .. }) => {
            edits.iter().map(crate::SectionEdit::typed).collect()
        }
        Operation::Mutation(Mutation::EditText { insert, .. }) => insert.clone(),
        _ => String::new(),
    }
}

pub(crate) fn spaces(text: &str) -> usize {
    text.matches(char::is_whitespace).count()
}

pub(crate) fn one_step(group: &[Action], older: &Action) -> bool {
    let words = |action| spaces(&typed(action));
    group.last().is_none_or(|newer| {
        together(newer, older)
            && newer.started() - older.at <= STEP_PAUSE_MS
            && !typed(older).contains('\n')
            && group.iter().chain([older]).map(words).sum::<usize>() <= STEP_WORDS
    })
}

pub(crate) fn undone(newest_first: &[Action]) -> HashSet<ActionId> {
    let mut undone = HashSet::new();
    for action in newest_first {
        if let Operation::Revert { reverted, .. } = &action.operation
            && !undone.contains(&action.id)
        {
            undone.extend(reverted.iter().cloned());
        }
    }
    undone
}

pub(crate) fn revertable(action: &Action) -> bool {
    matches!(
        action.operation,
        Operation::Mutation(_)
            | Operation::Run { .. }
            | Operation::App { .. }
            | Operation::Revert { .. }
            | Operation::Restore { .. }
    )
}

pub(crate) fn taking_back(carriers: Vec<&Action>) -> Result<Vec<&Action>, Error> {
    let wrote = |action: &Action| !action.changes.is_empty();
    let empties = |action: &Action| matches!(action.operation, Operation::Revert { .. });
    let taken = |action: &&Action| revertable(action) && (wrote(action) || empties(action));
    if !carriers.iter().all(taken) {
        return Err(Error::Purged);
    }
    let carriers: Vec<&Action> = carriers.into_iter().filter(|kept| wrote(kept)).collect();
    match carriers.is_empty() {
        true => Err(Error::NoChange),
        false => Ok(carriers),
    }
}

pub(crate) fn content_purged(action: &Action) -> bool {
    matches!(
        action.operation,
        Operation::Purged { .. } | Operation::Revert { purged: true, .. }
    )
}

fn page_of(action: &Action) -> Option<PageId> {
    action
        .changes
        .iter()
        .find_map(|(document, _)| match document {
            Document::Page(page) | Document::Comments(page) => Some(page.clone()),
            _ => None,
        })
}

const PURGED: [(&str, &str); 13] = [
    ("Source|Repositor", "Changed a Source"),
    ("Comment", "Changed a comment"),
    ("Automation", "Changed an Automation"),
    ("Role", "Changed a Role"),
    ("App", "Changed an App"),
    (
        "Capabilit|Skill|Instruction|TakeOver",
        "Changed Capabilities",
    ),
    ("Import", "Imported a file"),
    (
        "Text|Section|EditPage|Markdown|TurnInto|CodeLanguage",
        "Edited text",
    ),
    ("Row|Cell|ChangeValues|ChangeTables", "Changed rows"),
    ("Field|Option|Prefix|AddColumn", "Changed fields"),
    ("Table|Database", "Changed a Table"),
    ("Page|Template", "Changed a Page"),
    ("Proposed|Denied", "Proposal"),
];

fn purged_title(kind: &str) -> &'static str {
    let mut titles = PURGED.iter();
    let title = titles.find(|(parts, _)| parts.split('|').any(|part| kind.contains(part)));
    title.map_or("Changed a Block", |(_, title)| title)
}

struct Listing<'a> {
    documents: Option<Vec<Document>>,
    own: Option<Own<'a>>,
    pending: HashSet<ActionId>,
    runs: HashSet<ActionId>,
    listed: Vec<Action>,
}

impl<S: Store> Workspace<S> {
    pub fn entries(&mut self, query: &EntryQuery) -> Result<Entries, Error> {
        self.entries_for(&Permission::Owner, query, false)
    }

    pub fn entries_by_turn(&mut self, query: &EntryQuery) -> Result<Entries, Error> {
        self.entries_for(&Permission::Owner, query, true)
    }

    pub fn last_edit(&mut self, page: &PageId) -> Result<Option<(i64, Actor)>, Error> {
        Ok(self
            .page_edit_details(page, false)?
            .map(|(at, actor, _)| (at, actor)))
    }

    pub fn page_edit_details(
        &mut self,
        page: &PageId,
        first: bool,
    ) -> Result<Option<(i64, Actor, Option<String>)>, Error> {
        let query = EntryQuery {
            page: Some(page.clone()),
            actor: None,
            origin: None,
            before: None,
            block: None,
            agents: false,
            to_review: false,
            limit: if first { usize::MAX } else { 0 },
        };
        let mut edits = self.listing(&query, (true, false))?.listed.into_iter();
        let Some(action) = (if first {
            edits.next_back()
        } else {
            edits.next()
        }) else {
            return Ok(None);
        };
        let name = self.edit_name(&action);
        Ok(Some((action.at, action.actor, name)))
    }

    fn listing<'a>(
        &mut self,
        query: &'a EntryQuery,
        (edits, turns): (bool, bool),
    ) -> Result<Listing<'a>, Error> {
        let (documents, own) = match &query.page {
            Some(page) => {
                let (mut documents, row) = self.page_history(page)?;
                let comments = Document::Comments(page.clone());
                if !edits {
                    documents.push(comments.clone());
                }
                let own = match row {
                    Some(mut row) => {
                        if !edits {
                            row.text.push(comments);
                        }
                        Some(Own::Row(row))
                    }
                    None => match self.area_of(page) {
                        Ok(area) => {
                            let content = documents.clone();
                            documents.push(Document::Area(area));
                            Some(Own::Title(page, content))
                        }
                        Err(Error::NotFound) => None,
                        Err(error) => return Err(error),
                    },
                };
                (Some(documents), own)
            }
            None => (None, None),
        };
        let pending: HashSet<ActionId> = self.store.review_ids()?.into_iter().collect();
        let mut listed: Vec<Action> = Vec::new();
        let mut runs: HashSet<ActionId> = HashSet::new();
        let mut before = query.before.clone();
        let mut starts = 0;
        let mut read = 0;
        let mut reviewed = 0;
        while starts <= query.limit {
            let batch = batch_after(read);
            let page = match &documents {
                Some(documents) => self.store.history_of(documents, before.as_ref(), batch)?,
                None => self.store.history(before.as_ref(), batch)?,
            };
            let Some(last) = page.last() else {
                break;
            };
            before = Some(last.id.clone());
            read += page.len();
            let mut found = Vec::with_capacity(page.len());
            for action in page {
                if edits && !action.is_edit() {
                    continue;
                }
                reviewed += usize::from(pending.contains(&action.id));
                if self.listed(query, &pending, own.as_ref(), &action)? {
                    found.push(action);
                }
            }
            let fresh = found.iter().filter_map(|action| group_of(action, turns));
            let fresh: HashSet<&ActionId> = match query.before {
                Some(_) => fresh.filter(|run| !runs.contains(*run)).collect(),
                None => HashSet::new(),
            };
            let fresh: Vec<ActionId> = fresh.into_iter().cloned().collect();
            let parts = match fresh.is_empty() {
                true => HashMap::new(),
                false => parts_of(self.store.targeting(&fresh)?.iter(), turns),
            };
            for action in found {
                if let Some(run) = group_of(&action, turns) {
                    if !runs.insert(run.clone()) {
                        continue;
                    }
                    let newer = parts.get(run).into_iter().flatten();
                    let newer = newer.take_while(|part| part.id != action.id);
                    let within = (documents.as_deref(), own.as_ref());
                    if !self.concerning(query, &pending, within, newer)?.is_empty() {
                        continue;
                    }
                }
                if listed
                    .last()
                    .is_none_or(|newer| !joins(newer, &action, turns))
                {
                    starts += 1;
                }
                listed.push(action);
            }
            if query.to_review && query.before.is_none() && reviewed == pending.len() {
                break;
            }
        }
        Ok(Listing {
            documents,
            own,
            pending,
            runs,
            listed,
        })
    }

    pub(crate) fn entries_for(
        &mut self,
        reader: &Permission,
        query: &EntryQuery,
        turns: bool,
    ) -> Result<Entries, Error> {
        let Listing {
            documents,
            own,
            pending,
            runs,
            listed,
        } = self.listing(query, (false, turns))?;
        let known = listed.iter().map(|action| &action.id);
        let known: HashSet<ActionId> = known.cloned().chain(runs).collect();
        let ids: Vec<ActionId> = known.into_iter().collect();
        let targeting = self.store.targeting(&ids)?;
        let firsts = listed.iter().filter_map(|action| group_of(action, turns));
        let firsts: Vec<ActionId> = firsts.cloned().collect();
        let firsts = self.store.actions(&firsts)?;
        let mut parts = parts_of(targeting.iter().chain(&firsts), turns);
        let undone = undone(&targeting);
        let reverters = reverters(&targeting);
        let known: HashMap<ActionId, Action> = targeting
            .into_iter()
            .chain(firsts)
            .chain(listed.iter().cloned())
            .map(|action| (action.id.clone(), action))
            .collect();
        let mut kept_by: HashMap<&ActionId, &Actor> = HashMap::new();
        for action in known.values() {
            if let Operation::Keep { kept } = &action.operation {
                for id in kept {
                    kept_by.insert(id, &action.actor);
                }
            }
        }
        let titles = self.page_titles()?;
        let mut named = Known::of(&known);
        let mut entries: Vec<Entry> = Vec::new();
        let mut more = false;
        let mut last: Option<Action> = None;
        let mut lines = 0;
        let mut each: Vec<(Action, ActionId, Option<EntryTurn>)> = Vec::new();
        for action in listed {
            let cursor = action.id.clone();
            let turn = turn_of(&action).filter(|_| turns).cloned();
            let Some((turn, all)) = turn.and_then(|turn| Some((parts.remove(&turn)?, turn))) else {
                each.push((action, cursor, None));
                continue;
            };
            let within = (documents.as_deref(), own.as_ref());
            let here = self.concerning(query, &pending, within, turn.iter())?;
            let told = self.turn_places(&all, &turn, &titles)?;
            for (part, told) in turn.into_iter().zip(told) {
                if here.contains(&part.id) {
                    each.push((part, cursor.clone(), told));
                }
            }
        }
        let mut line: Option<ActionId> = None;
        for (action, cursor, turn) in each {
            let joins = last.as_ref().is_some_and(|newer| {
                joins(newer, &action, turns)
                    && undone.contains(&newer.id) == undone.contains(&action.id)
            });
            if joins && let Some(entry) = entries.last_mut() {
                if pending.contains(&action.id) {
                    entry.review = Some(crate::ReviewState::ToReview);
                }
                entry.actions.push(action.id.clone());
                entry.cursor = cursor;
                last = Some(action);
                continue;
            }
            if line.as_ref() != Some(&cursor) {
                if lines == query.limit {
                    more = true;
                    break;
                }
                lines += 1;
                line = Some(cursor.clone());
            }
            let purged = matches!(action.operation, Operation::Purged { .. });
            let deleted_table = match &action.operation {
                Operation::Mutation(Mutation::DeleteTable { block })
                    if self.table_name(block)?.is_none()
                        && self
                            .any_table_name(block)
                            .is_some_and(|name| !name.is_empty()) =>
                {
                    Some(block.clone())
                }
                _ => None,
            };
            let deleted_source = match &action.operation {
                Operation::Mutation(Mutation::RemoveSource { source })
                    if matches!(self.area_of_source(source), Err(Error::NotFound))
                        && self
                            .any_source_name(source)
                            .is_some_and(|name| !name.is_empty()) =>
                {
                    Some(source.clone())
                }
                _ => None,
            };
            let deleted_page = match &action.operation {
                Operation::Mutation(Mutation::DeletePage { page })
                    if !titles.contains_key(page)
                        && self
                            .any_page(page)
                            .is_some_and(|(_, title)| !title.is_empty()) =>
                {
                    Some(page.clone())
                }
                _ => None,
            };
            let mut run = run_of(&action)
                .and_then(|run| parts.remove(run))
                .unwrap_or_else(|| vec![action.clone()]);
            let mut all_undone = run.iter().all(|part| undone.contains(&part.id));
            if !all_undone && run.iter().any(|part| undone.contains(&part.id)) {
                let within = (documents.as_deref(), own.as_ref());
                let here = self.concerning(query, &pending, within, run.iter())?;
                if here.iter().all(|part| undone.contains(part)) {
                    all_undone = true;
                    run.retain(|part| here.contains(&part.id));
                }
            }
            run.retain(|part| all_undone || !undone.contains(&part.id));
            let carried = run.iter();
            let carried = carried.map(|part| known.get(&carrier(&reverters, &part.id)));
            let carried: Option<Vec<&Action>> = carried.collect();
            let can_revert = !all_undone
                && (carried.and_then(|carried| taking_back(carried).ok()))
                    .is_some_and(|all| all.iter().all(|kept| self.offered(kept).unwrap_or(false)));
            let filled = nameless_filled(&run);
            entries.push(Entry {
                actions: run.iter().map(|part| part.id.clone()).collect(),
                cursor,
                at: action.at,
                actor: action.actor.clone(),
                approver: action.approver.clone(),
                quiet: action.quiet,
                origin: action.origin.clone(),
                permission: action.permission.clone(),
                title: match filled {
                    Some(filled) => self.names_told(reader, &filled, &titles, &mut named),
                    None => self.title(reader, &action.operation, &titles, &mut named),
                },
                page: page_of(&action),
                undone: all_undone,
                revertable: can_revert,
                purged,
                deleted_table,
                deleted_page,
                deleted_source,
                review: if run.iter().any(|part| pending.contains(&part.id)) {
                    Some(crate::ReviewState::ToReview)
                } else {
                    let kept = run.iter().find_map(|part| kept_by.get(&part.id));
                    kept.map(|actor| crate::ReviewState::Kept((*actor).clone()))
                },
                skipped: self.skipped_in(&run)?,
                stopped: match &action.operation {
                    Operation::Run { stopped, .. } => stopped
                        .as_ref()
                        .map(|broken| self.broken_text(broken))
                        .transpose()?,
                    _ => None,
                },
                turn,
            });
            last = Some(action);
        }
        Ok(Entries { entries, more })
    }

    fn concerning<'a>(
        &mut self,
        query: &EntryQuery,
        pending: &HashSet<ActionId>,
        (documents, own): (Option<&[Document]>, Option<&Own<'_>>),
        parts: impl Iterator<Item = &'a Action>,
    ) -> Result<Vec<ActionId>, Error> {
        let mut found = Vec::new();
        for part in parts {
            if documents.is_none_or(|all| changes_any(part, all))
                && self.listed(query, pending, own, part)?
            {
                found.push(part.id.clone());
            }
        }
        Ok(found)
    }

    fn listed(
        &mut self,
        query: &EntryQuery,
        pending: &HashSet<ActionId>,
        own: Option<&Own<'_>>,
        action: &Action,
    ) -> Result<bool, Error> {
        let actor = query.actor.as_ref();
        let origin = query.origin.as_ref();
        let shown = actor.is_none_or(|actor| *actor == action.actor)
            && origin.is_none_or(|origin| *origin == action.origin)
            && (!query.agents || crate::by_agent(&action.actor))
            && (!query.to_review || pending.contains(&action.id))
            && query
                .block
                .as_ref()
                .is_none_or(|block| self.touches_block(action, block));
        match own {
            Some(Own::Row(own)) if shown => self.concerns_row_page(action, own),
            Some(Own::Title(page, content)) if shown => {
                Ok(changes_any(action, content) || self.retitles(action, page)?)
            }
            _ => Ok(shown),
        }
    }

    pub fn page_holding(&mut self, ids: &[ActionId]) -> Result<Option<PageId>, Error> {
        let actions = self.actions(ids)?;
        if let Some(page) = actions.iter().find_map(page_of) {
            return Ok(Some(page));
        }
        let mut changes = actions.iter().flat_map(|action| &action.changes);
        let Some(table) = changes.find_map(|(document, _)| match document {
            Document::Table(table) => Some(table),
            _ => None,
        }) else {
            return Ok(None);
        };
        let shown = match self.table_views(table) {
            Err(Error::NotFound) => return Ok(None),
            shown => shown?,
        };
        for (page, _) in shown {
            match self.area_of(&page) {
                Err(Error::NotFound) => {}
                area => return area.map(|_| Some(page)),
            }
        }
        Ok(None)
    }

    pub fn later_change(&mut self, ids: &[ActionId]) -> Result<Option<(ActionId, String)>, Error> {
        let recent = self.reaching(ids)?;
        let Some(oldest) = recent.iter().rposition(|action| ids.contains(&action.id)) else {
            return Ok(None);
        };
        let mut undoes: HashMap<Document, HashSet<(automerge::ObjId, String)>> = HashMap::new();
        let mut turned: HashSet<automerge::ObjId> = HashSet::new();
        for (document, hash) in recent
            .iter()
            .filter(|action| ids.contains(&action.id))
            .flat_map(|action| &action.changes)
        {
            let Some(patches) = self.patches_of(document, hash)? else {
                continue;
            };
            let keys = crate::patch::touched(&patches);
            let deletes = keys.iter().filter(|(_, key)| key == DELETED);
            turned.extend(deletes.map(|(entry, _)| entry.clone()));
            let holders = patches.iter().flat_map(|patch| &patch.path);
            let holders = holders.map(|(holder, _)| (holder.clone(), DELETED.to_owned()));
            let undoes = undoes.entry(document.clone()).or_default();
            undoes.extend(keys.into_iter().chain(holders));
        }
        let standing = crate::revision_undo::left_standing(&recent[..oldest]);
        let later = recent[..oldest].iter().rev();
        let later = later.filter(|action| !ids.contains(&action.id));
        for action in later.filter(|action| standing.contains(&action.id)) {
            for (document, hash) in &action.changes {
                let Some(keys) = undoes.get(document) else {
                    continue;
                };
                let may_touch = self.held(document)?.is_some_and(|doc| {
                    let change = doc.get_change_by_hash(hash);
                    change
                        .is_some_and(|change| crate::patch::may_touch(doc, &change, keys, &turned))
                });
                if !may_touch {
                    continue;
                }
                let Some(patches) = self.patches_of(document, hash)? else {
                    continue;
                };
                let mut holders = patches.iter().flat_map(|patch| &patch.path);
                if holders.any(|(holder, _)| turned.contains(holder))
                    || crate::patch::touched(&patches)
                        .iter()
                        .any(|key| keys.contains(key))
                {
                    let titles = self.page_titles()?;
                    let known: HashMap<ActionId, Action> = recent
                        .iter()
                        .map(|action| (action.id.clone(), action.clone()))
                        .collect();
                    let known = &mut Known::of(&known);
                    let reader = &Permission::Owner;
                    let title = self.title(reader, &action.operation, &titles, known);
                    return Ok(Some((action.id.clone(), title)));
                }
            }
        }
        Ok(None)
    }

    fn past_action(&mut self, id: &ActionId, known: &mut Known) -> Option<Action> {
        if let Some(action) = known.actions.and_then(|actions| actions.get(id)) {
            return Some(action.clone());
        }
        let load = || self.store.action(id).ok().flatten();
        known.older.entry(id.clone()).or_insert_with(load).clone()
    }

    fn reverted(&mut self, ids: &[ActionId], known: &mut Known) -> Vec<Action> {
        let first = ids.first().and_then(|id| self.past_action(id, known));
        let is_run = |action: &Action| matches!(action.operation, Operation::Run { .. });
        let rest = match first.as_ref().is_some_and(is_run) {
            true => &ids[1..],
            false => &[],
        };
        let rest = rest.iter().filter_map(|id| self.past_action(id, known));
        first.into_iter().chain(rest).collect()
    }

    pub(crate) fn title(
        &mut self,
        reader: &Permission,
        operation: &Operation,
        titles: &HashMap<PageId, String>,
        known: &mut Known,
    ) -> String {
        known.counts = *reader == Permission::Owner;
        let title = match operation {
            Operation::Mutation(Mutation::SetAutomationOn { automation, on }) => {
                let name = ToldName::Automation(automation.clone()).later();
                let state = if *on { "on" } else { "off" };
                format!("Turned {name} {state}")
            }
            _ => self.nameless_title(operation, known),
        };
        self.names_told(reader, &title, titles, known)
    }

    pub(crate) fn nameless_title(&mut self, operation: &Operation, known: &mut Known) -> String {
        let page = |page: &PageId| ToldName::Page(page.clone()).later();
        let table = |table: &BlockId| ToldName::Table(table.clone()).later();
        match operation {
            Operation::Proposed { description, .. } => {
                format!("Proposed: {}", crate::proposal::shown(description))
            }
            Operation::Denied { description, .. } => {
                format!("Denied: {}", crate::proposal::shown(description))
            }
            Operation::CreateWorkspace => "Created the Workspace".into(),
            Operation::Keep { kept } => match kept.len() {
                1 => "Kept 1 change".into(),
                count => format!("Kept {count} changes"),
            },
            Operation::Purged { kind } => {
                format!("{} · content deleted for good", purged_title(kind))
            }
            Operation::Purge {
                target: Purge::Page(target),
            } => format!("Deleted the earlier versions of {}", page(target)),
            Operation::Purge {
                target: Purge::Table(target),
            } => match self.table_name(target).ok().flatten() {
                Some(_) => format!("Deleted the earlier versions of {}", table(target)),
                None => "Deleted a Table for good".into(),
            },
            Operation::Purge {
                target: Purge::Source(_),
            } => "Deleted a Source for good".into(),
            Operation::Purge {
                target: Purge::App(_),
            } => "Deleted an App for good".into(),
            Operation::Restore { page: target, .. } => {
                format!("Restored a version of {}", page(target))
            }
            Operation::App { action, .. } => format!("Ran the App action {}", quoted(action)),
            Operation::Run {
                automation,
                stopped,
                ..
            } => {
                let ran = if stopped.is_some() { "Stopped" } else { "Ran" };
                format!("{ran} {}", ToldName::Automation(automation.clone()).later())
            }
            Operation::Revert { reverted, kind, .. } => {
                let mut title = String::new();
                let mut next = (reverted.clone(), *kind);
                for _ in 0..REVERTS_NAMED {
                    let (reverted, kind) = &next;
                    title.push_str(match kind {
                        RevertKind::Revert => "Reverted: ",
                        RevertKind::Undo => "Undo: ",
                        RevertKind::Redo => "Redo: ",
                    });
                    let mut parts = self.reverted(reverted, known);
                    if let (
                        RevertKind::Redo,
                        Some(Operation::Revert {
                            kind: RevertKind::Undo,
                            reverted: undone,
                            ..
                        }),
                    ) = (kind, parts.first().map(|action| &action.operation))
                    {
                        parts = self.reverted(&undone.clone(), known);
                    }
                    if let Some(filled) = nameless_filled(&parts) {
                        return title + &filled;
                    }
                    match parts.into_iter().next() {
                        Some(Action {
                            operation: Operation::Revert { reverted, kind, .. },
                            ..
                        }) => next = (reverted, kind),
                        Some(first) => {
                            title += &self.nameless_title(&first.operation, known);
                            return match self.turn_changes(&first, reverted) {
                                0 | 1 => title,
                                all if known.counts => format!("{title} and {} more", all - 1),
                                _ => title + " and more",
                            };
                        }
                        None => break,
                    }
                }
                title + "a change"
            }
            Operation::Mutation(mutation) => match mutation {
                Mutation::CreateArea { name, .. } => format!("Created the area {}", quoted(name)),
                Mutation::RenameArea { name, .. } => format!("Renamed an area to {}", quoted(name)),
                Mutation::CreateApp { .. } => "Created an App".into(),
                Mutation::AddAppView { .. } => "Added an App View".into(),
                Mutation::SetAppDraftFile { .. }
                | Mutation::SetAppDraftAsset { .. }
                | Mutation::RemoveAppDraftFile { .. }
                | Mutation::SetAppDraftSummary { .. } => "Changed an App draft".into(),
                Mutation::SetAppDraftCheck { .. } => "Checked an App draft".into(),
                Mutation::DiscardAppDraft { .. } => "Discarded an App draft".into(),
                Mutation::ApplyAppDraft { number, .. } => format!("Applied v{number}"),
                Mutation::RestoreAppVersion { number, .. } => format!("Restored v{number}"),
                Mutation::BindAppConnection { .. } | Mutation::UnbindAppConnection { .. } => {
                    "Changed an App's connections".into()
                }
                Mutation::SetAppDraftConnection { .. }
                | Mutation::RemoveAppDraftConnection { .. } => {
                    "Changed an App draft's connections".into()
                }
                Mutation::RenameWorkspace { .. } => "Renamed the Workspace".into(),
                Mutation::SetWorkspaceIcon { .. } => "Changed the icon of the Workspace".into(),
                Mutation::CreatePage { title, .. } => format!("Created the Page {}", quoted(title)),
                Mutation::DuplicatePage {
                    page: on, template, ..
                } => {
                    let what = if *template {
                        "Saved as template"
                    } else {
                        "Duplicated"
                    };
                    format!("{what} {}", page(on))
                }
                Mutation::CreatePageFrom {
                    template,
                    title,
                    parent,
                    ..
                } => {
                    let made = match title {
                        Some(title) => format!("the Page {}", quoted(title)),
                        None => "a Page".into(),
                    };
                    let under = parent.as_ref().map(|on| format!(" under {}", page(on)));
                    let under = under.unwrap_or_default();
                    format!("Created {made} from {}{under}", page(template))
                }
                Mutation::DeletePage { page } => {
                    format!("Deleted {}", ToldName::ThePage(page.clone()).later())
                }
                Mutation::MovePage { page: on, .. } => format!("Moved the Page {}", page(on)),
                Mutation::InsertTemplate {
                    page: on, template, ..
                } => {
                    format!("Inserted {} into {}", page(template), page(on))
                }
                Mutation::CopyBlock { page: on, .. } => {
                    format!("Copied a Block into {}", page(on))
                }
                Mutation::ImportMarkdown { files, .. } => match files.as_slice() {
                    [file] => format!("Imported {}", quoted(&file.path)),
                    files => format!("Imported {} Markdown files", files.len()),
                },
                Mutation::RenamePage { title, .. } => {
                    format!("Renamed a Page to {}", quoted(title))
                }
                Mutation::SetPageSpelling { page: on, .. } => {
                    format!("Changed spelling for {}", page(on))
                }
                Mutation::SetPageIcon { page: on, .. } => {
                    format!("Changed the icon of {}", page(on))
                }
                Mutation::AddSource { name, .. } => format!("Added the Source {}", quoted(name)),
                Mutation::RenameSource { name, .. } => {
                    format!("Renamed a Source to {}", quoted(name))
                }
                Mutation::RemoveSource { source } => {
                    format!("Removed {}", ToldName::TheSource(source.clone()).later())
                }
                Mutation::MoveSource { source, .. } => {
                    format!("Moved {}", ToldName::TheSource(source.clone()).later())
                }
                Mutation::AddRepositories { repositories, .. } => match repositories.as_slice() {
                    [repository] => format!(
                        "Added the GitHub repository {}",
                        quoted(&format!("{}/{}", repository.owner, repository.name))
                    ),
                    repositories => format!("Added {} GitHub repositories", repositories.len()),
                },
                Mutation::ChangeRepository { .. } => "Changed a Source's repository".into(),
                Mutation::FollowRepositoryRename { .. } => "Followed GitHub's rename".into(),
                Mutation::AddSourceTab { name, .. } => {
                    format!("Added the View tab {}", quoted(name))
                }
                Mutation::UpdateSourceTab { name, .. } => {
                    format!("Changed the View tab {}", quoted(name))
                }
                Mutation::MoveSourceTab { .. } => "Moved a View tab".into(),
                Mutation::RemoveSourceTab { .. } => "Removed a View tab".into(),
                Mutation::AddSection { page: on, .. }
                | Mutation::EditText { page: on, .. }
                | Mutation::EditSection { page: on, .. }
                | Mutation::BreakSection { page: on, .. }
                | Mutation::JoinSection { page: on, .. }
                | Mutation::TurnIntoCode { page: on, .. }
                | Mutation::TurnIntoText { page: on, .. }
                | Mutation::TurnIntoMath { page: on, .. }
                | Mutation::PasteMarkdown { page: on, .. }
                | Mutation::EditPage { page: on, .. }
                | Mutation::SetCodeLanguage { page: on, .. } => {
                    format!("Edited text on {}", page(on))
                }
                Mutation::TurnBlocks { page: on, turn, .. } => {
                    format!("Turned Blocks on {} into {}", page(on), turn.name())
                }
                Mutation::RemoveView { page: on, .. } => {
                    format!("Removed a Block from {}", page(on))
                }
                Mutation::RemoveViews { page: on, .. } => {
                    format!("Removed Blocks from {}", page(on))
                }
                Mutation::MoveViews { page: on, .. } => format!("Moved Blocks on {}", page(on)),
                Mutation::SetTile { page: on, .. } => {
                    format!("Arranged {}", page(on))
                }
                Mutation::AddMediaBlock { page: on, .. }
                | Mutation::AddWhiteboardBlock { page: on, .. }
                | Mutation::AddCalculationBlock { page: on, .. }
                | Mutation::AddChartBlock { page: on, .. }
                | Mutation::AddConversationBlock { page: on, .. }
                | Mutation::AddEmbed { page: on, .. } => {
                    format!("Added a Block to {}", page(on))
                }
                Mutation::FollowConversationTitle { page: on, .. } => {
                    format!("Followed a conversation's title on {}", page(on))
                }
                Mutation::AddTab { target, .. }
                | Mutation::SetTab { target, .. }
                | Mutation::MoveTab { target, .. }
                | Mutation::RemoveTab { target, .. } => match target {
                    crate::TabTarget::View { page: on, .. } => {
                        format!("Changed a Block on {}", page(on))
                    }
                    crate::TabTarget::Table { block } => {
                        format!("Changed the tabs of {}", table(block))
                    }
                },
                Mutation::SetChart { page: on, .. }
                | Mutation::SetConversation { page: on, .. }
                | Mutation::SetEmbed { page: on, .. }
                | Mutation::SetConversationHeight { page: on, .. }
                | Mutation::AddLine { page: on, .. }
                | Mutation::SetLine { page: on, .. }
                | Mutation::RemoveLine { page: on, .. }
                | Mutation::SetDrawingStyle { page: on, .. }
                | Mutation::EditDrawing { page: on, .. }
                | Mutation::RenameView { page: on, .. }
                | Mutation::JoinField { page: on, .. }
                | Mutation::JoinValue { page: on, .. }
                | Mutation::NameColumn { page: on, .. }
                | Mutation::ShowColumn { page: on, .. }
                | Mutation::OrderValues { page: on, .. } => {
                    format!("Changed a Block on {}", page(on))
                }
                Mutation::AddDatabaseBlock { name, .. }
                | Mutation::AddTableBlock { name, .. }
                | Mutation::PasteTable { name, .. }
                | Mutation::CreateTable { name, .. } => {
                    format!("Created the Table {}", quoted(name))
                }
                Mutation::DuplicateTable { table: from, .. } => {
                    format!("Duplicated the Table {}", table(from))
                }
                Mutation::AddTableView {
                    table: shown,
                    page: on,
                    ..
                } => {
                    format!("Added a View of {} to {}", table(shown), page(on))
                }
                Mutation::SetViewTable {
                    page: on,
                    table: to,
                    ..
                } => {
                    format!(
                        "Changed the Table of a View on {} to {}",
                        page(on),
                        table(to)
                    )
                }
                Mutation::SetViewTables { page: on, .. } => {
                    format!("Changed the Tables of a View on {}", page(on))
                }
                Mutation::MoveTable { block, .. } => format!("Moved the Table {}", table(block)),
                Mutation::DeleteTable { block } => {
                    format!("Deleted the Table {}", table(block))
                }
                Mutation::RenameDatabase { name, .. } => {
                    format!("Renamed a Table to {}", quoted(name))
                }
                Mutation::SetTableIcon { block, .. } => {
                    format!("Changed the icon of {}", table(block))
                }
                Mutation::SetPageTemplate { block, .. } => {
                    format!("Changed the Page template of {}", table(block))
                }
                Mutation::AddField { block, .. }
                | Mutation::AddFields { block, .. }
                | Mutation::AddIdField { block, .. }
                | Mutation::SetPrefix { block, .. }
                | Mutation::RenameField { block, .. }
                | Mutation::SetFieldFormula { block, .. }
                | Mutation::SetFieldLink { block, .. }
                | Mutation::RemoveField { block, .. }
                | Mutation::AddOption { block, .. }
                | Mutation::SetOption { block, .. }
                | Mutation::RemoveOption { block, .. }
                | Mutation::SetFieldKind { block, .. }
                | Mutation::SetFieldAddress { block, .. }
                | Mutation::SetFieldSeveral { block, .. }
                | Mutation::SetFieldFormat { block, .. } => {
                    format!("Changed the fields of {}", table(block))
                }
                Mutation::AddColumn { page: on, .. } => {
                    format!("Added a field to a View on {}", page(on))
                }
                Mutation::AddRow { block, .. } | Mutation::AddViewRow { block, .. } => {
                    format!("Added a row to {}", table(block))
                }
                Mutation::RemoveRow { block, .. } => {
                    format!("Deleted a row of {}", table(block))
                }
                Mutation::AddRows { block, rows } => {
                    format!("Added {} rows to {}", rows.len(), table(block))
                }
                Mutation::SetRows {
                    block,
                    sets,
                    placed,
                } => rows_set(block, sets, placed.as_ref()),
                Mutation::RemoveRows { block, rows } => {
                    format!("Deleted {} rows of {}", rows.len(), table(block))
                }
                Mutation::MoveRows {
                    from,
                    rows,
                    to,
                    fields,
                    apart,
                } => {
                    let what = match rows.as_slice() {
                        [row] => ToldName::Row(from.clone(), row.clone()).later(),
                        rows => format!("{} rows", rows.len()),
                    };
                    let apart = self.goes_apart(from, to, *apart).unwrap_or(*apart);
                    let how = moved_fields(from, fields, apart);
                    let (from, to) = (table(from), table(to));
                    format!("Moved {what} from {from} to {to}{how}")
                }
                Mutation::MoveRow { block, .. } | Mutation::MoveViewRow { block, .. } => {
                    format!("Moved a row of {}", table(block))
                }
                Mutation::SetCell { block, .. } | Mutation::SetFirstCell { block, .. } => {
                    format!("Changed a cell of {}", table(block))
                }
                Mutation::ImportTables {
                    file, made, tables, ..
                } => format!("Imported {}{}", quoted(file), imported_into(made, tables)),
                Mutation::ChangeTables { tables }
                    if let Some((at, merge)) = crate::row_merge::merge_in(tables) =>
                {
                    let row = |row: &RowId| ToldName::Row(at.clone(), row.clone()).later();
                    let (other, keep) = (row(&merge.other), row(&merge.keep));
                    let rows: usize = tables.iter().map(|it| it.counted().changed).sum();
                    let rows = match rows {
                        1 => "1 row".to_owned(),
                        rows => format!("{rows} rows"),
                    };
                    format!(
                        "Merged {other} into {keep} in {}, changed {rows}",
                        table(at)
                    )
                }
                Mutation::ChangeTables { tables } => tables.last().map_or_else(String::new, |it| {
                    let count = it.counted();
                    let told = [
                        ("Changed", count.changed),
                        ("Added", count.added),
                        ("Deleted", count.removed),
                    ];
                    let mut told = told.into_iter().filter(|(_, rows)| *rows > 0);
                    let (did, rows) = told.next().unwrap_or(("Changed", 0));
                    let also: String = told
                        .map(|(did, rows)| format!(", {} {rows}", did.to_lowercase()))
                        .collect();
                    let rows = match rows {
                        0 => "the fields".to_owned(),
                        1 => "1 row".to_owned(),
                        rows => format!("{rows} rows"),
                    };
                    format!("{did} {rows}{also} of {}", table(&it.table))
                }),
                Mutation::SetCells { block, .. } | Mutation::ChangeValues { block, .. } => {
                    format!("Changed cells of {}", table(block))
                }
                Mutation::SetOutsideRow { block, state, .. } => {
                    let what = match state {
                        crate::OutsideState::Passed => "Checked a row from outside in",
                        crate::OutsideState::LetThrough => "Let a held back row through in",
                        _ => "Held back a row from outside in",
                    };
                    format!("{what} {}", table(block))
                }
                Mutation::CreateAutomation { setup } => {
                    format!("Created the Automation {}", quoted(&setup.name))
                }
                Mutation::SetAutomation { setup, .. } => {
                    format!("Changed the Automation {}", quoted(&setup.name))
                }
                Mutation::SetAutomationOn { on, .. } => if *on {
                    "Turned an Automation on"
                } else {
                    "Turned an Automation off"
                }
                .into(),
                Mutation::SetAutomationRole { .. } => {
                    "Changed the Role an Automation runs as".into()
                }
                Mutation::RemoveAutomation { .. } => "Deleted an Automation".into(),
                Mutation::EditTemplate { template, .. } => {
                    format!("Made the template {} editable", page(template))
                }
                Mutation::SetTemplateRemoved { template, removed } => match removed {
                    true => format!("Removed the template {}", page(template)),
                    false => format!("Brought back the template {}", page(template)),
                },
                Mutation::LeaveAutomationsOff { .. } => "Left Automations off".into(),
                Mutation::CreateRole { setup } => {
                    format!("Created the Role {}", quoted(&setup.name))
                }
                Mutation::SetRole { setup, .. } => {
                    format!("Changed the Role {}", quoted(&setup.name))
                }
                Mutation::RemoveRole { .. } => "Deleted a Role".into(),
                Mutation::ProtectTable {
                    table: protected, ..
                } => {
                    format!("Protected {}", table(protected))
                }
                Mutation::UnprotectTable { table: protected } => {
                    format!("Stopped protecting {}", table(protected))
                }
                Mutation::SetAgentRole { .. } => "Changed an agent's Role".into(),
                Mutation::ProtectPage {
                    page: protected, ..
                } => {
                    format!("Protected {}", page(protected))
                }
                Mutation::UnprotectPage { page: protected } => {
                    format!("Stopped protecting {}", page(protected))
                }
                Mutation::AddComment {
                    page: on, answers, ..
                } => match answers {
                    Some(_) => format!("Answered a comment on {}", page(on)),
                    None => format!("Commented on {}", page(on)),
                },
                Mutation::EditComment { page: on, .. } => {
                    format!("Edited a comment on {}", page(on))
                }
                Mutation::ResolveComment {
                    page: on, resolved, ..
                } => {
                    let what = if *resolved { "Resolved" } else { "Reopened" };
                    format!("{what} a comment on {}", page(on))
                }
                Mutation::DeleteComment { page: on, .. } => {
                    format!("Deleted a comment on {}", page(on))
                }
                Mutation::ProtectSource { .. } => "Protected a Source".into(),
                Mutation::UnprotectSource { .. } => "Stopped protecting a Source".into(),
                Mutation::RequestAgentGrant { .. } => "Asked for an agent thread's access".into(),
                Mutation::AllowAgentGrant { .. } => "Allowed an agent thread".into(),
                Mutation::DenyAgentGrant { .. } => "Denied an agent thread's access".into(),
                Mutation::UnlinkAgentGrants { .. } => {
                    "Ended the access of an unlinked agent host's threads".into()
                }
                Mutation::RevokeAgentGrant { .. } => "Revoked an agent thread's access".into(),
                Mutation::CreateCapabilities { .. }
                | Mutation::NewInstruction { .. }
                | Mutation::NewSkill { .. }
                | Mutation::AddSkillFile { .. }
                | Mutation::NewMcpServer { .. }
                | Mutation::RenameCapability { .. }
                | Mutation::DeleteCapability { .. }
                | Mutation::SetCodeText { .. }
                | Mutation::SetSkillDescription { .. }
                | Mutation::SetSkillByName { .. }
                | Mutation::CreateSet { .. }
                | Mutation::RenameSet { .. }
                | Mutation::DeleteSet { .. }
                | Mutation::SwitchSetEntry { .. }
                | Mutation::SetDefaultSet { .. }
                | Mutation::NewCli { .. }
                | Mutation::EditCli { .. }
                | Mutation::DeleteCli { .. }
                | Mutation::NewFolder { .. }
                | Mutation::RenameFolder { .. }
                | Mutation::DeleteFolder { .. }
                | Mutation::MoveToFolder { .. }
                | Mutation::SkipVersion { .. }
                | Mutation::StartCapabilities
                | Mutation::TakeOver { .. } => self.capability_title(mutation),
            },
        }
    }

    pub(crate) fn page_titles(&mut self) -> Result<HashMap<PageId, String>, Error> {
        let mut titles = HashMap::new();
        for area in self.all_areas()? {
            for page in self.pages(&area.id)? {
                titles.insert(page.id, page.title);
            }
        }
        Ok(titles)
    }

    pub(crate) fn any_table_name(&mut self, table: &BlockId) -> Option<String> {
        let doc = self.doc(&Document::Workspace).ok()?;
        let map = crate::model::child(doc, &automerge::ROOT, crate::model::TABLES)?;
        let entry = crate::model::child(doc, &map, table.as_str())?;
        crate::model::string(doc, &entry, crate::model::NAME)
    }

    pub(crate) fn view_tables(&mut self, view: &View) -> Result<Vec<BlockId>, Error> {
        match view.kind {
            BlockKind::Database if view.joined.is_none() => Ok(vec![view.block.clone()]),
            BlockKind::App => self.app_tables(&view.block),
            _ => Ok(Vec::new()),
        }
    }

    pub(crate) fn page_documents(&mut self, page: &PageId) -> Result<Vec<Document>, Error> {
        let mut documents = vec![Document::Page(page.clone())];
        for view in self.views(page, 0, usize::MAX)? {
            if view.kind == BlockKind::App {
                documents.push(Document::App(view.block.clone()));
            }
            for table in self.view_tables(&view)? {
                let table = Document::Table(table);
                if !documents.contains(&table) {
                    documents.push(table);
                }
            }
        }
        Ok(documents)
    }

    pub(crate) fn page_history(
        &mut self,
        page: &PageId,
    ) -> Result<(Vec<Document>, Option<RowPage>), Error> {
        let mut documents = self.page_documents(page)?;
        let own = match self.row_of(page)? {
            Some((table, row)) => {
                let text = documents.clone();
                let places = self.places_of(&table, &row)?;
                for (table, _) in &places {
                    let table = Document::Table(table.clone());
                    if !documents.contains(&table) {
                        documents.push(table);
                    }
                }
                Some(RowPage { places, text })
            }
            None => None,
        };
        Ok((documents, own))
    }

    pub(crate) fn concerns_row_page(
        &mut self,
        action: &Action,
        own: &RowPage,
    ) -> Result<bool, Error> {
        if action
            .changes
            .iter()
            .any(|(document, _)| own.text.contains(document))
        {
            return Ok(true);
        }
        match &action.operation {
            Operation::Mutation(mutation) => {
                if let Some((table, rows)) = mutation.rows() {
                    let mut places = own.places.iter();
                    return Ok(places.any(|(known, row)| known == table && rows.contains(&row)));
                }
                if matches!(
                    mutation,
                    Mutation::AddRow { .. }
                        | Mutation::AddRows { .. }
                        | Mutation::AddViewRow { .. }
                        | Mutation::DuplicateTable { .. }
                ) {
                    return self.any_place(own, |w, table, row| w.adds_row(action, table, row));
                }
                let every_row = matches!(
                    mutation,
                    Mutation::SetFieldKind { .. }
                        | Mutation::SetFieldAddress { .. }
                        | Mutation::SetFieldSeveral { .. }
                        | Mutation::RemoveOption { .. }
                        | Mutation::ChangeTables { .. }
                        | Mutation::ImportTables { .. }
                );
                Ok(every_row
                    && self.any_place(own, |w, table, row| w.touches_row(action, table, row))?)
            }
            Operation::Run { .. }
            | Operation::App { .. }
            | Operation::Revert { .. }
            | Operation::Restore { .. } => {
                self.any_place(own, |w, table, row| w.touches_row(action, table, row))
            }
            _ => Ok(false),
        }
    }

    fn any_place(
        &mut self,
        own: &RowPage,
        mut found: impl FnMut(&mut Self, &BlockId, &RowId) -> Result<bool, Error>,
    ) -> Result<bool, Error> {
        for (table, row) in &own.places {
            if found(self, table, row)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn adds_row(&mut self, action: &Action, table: &BlockId, row: &RowId) -> Result<bool, Error> {
        let Some(doc) = self.held(&Document::Table(table.clone()))? else {
            return Ok(false);
        };
        Ok(action.changes.iter().any(|(document, hash)| {
            matches!(document, Document::Table(changed) if changed == table)
                && doc.get_change_by_hash(hash).is_some_and(|change| {
                    change
                        .decode()
                        .operations
                        .iter()
                        .any(|op| matches!(&op.key, Key::Map(key) if key == row.as_str()))
                })
        }))
    }

    pub(crate) fn readable_after(&mut self, actions: &[ActionId]) -> Result<(), Error> {
        if self.store.unreadable_after(actions)? {
            return Err(Error::Storage(
                "a change from a newer Liquid lies after this point".into(),
            ));
        }
        Ok(())
    }

    pub fn undone(&mut self, ids: &[ActionId]) -> Result<Vec<ActionId>, Error> {
        let undone = undone(&self.reaching(ids)?);
        Ok(ids
            .iter()
            .filter(|id| undone.contains(id))
            .cloned()
            .collect())
    }

    pub(crate) fn reaching(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        let mut all: Vec<Action> = Vec::new();
        let mut missing: HashSet<&ActionId> = ids.iter().collect();
        while !missing.is_empty() {
            let before = all.last().map(|action| &action.id);
            let page = self.store.history(before, batch_after(all.len()))?;
            if page.is_empty() {
                break;
            }
            for action in &page {
                missing.remove(&action.id);
            }
            all.extend(page);
        }
        Ok(all)
    }

    pub(crate) fn actions(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        let mut found = self.store.actions(ids)?;
        if found.len() != ids.len() {
            return Err(Error::NotFound);
        }
        found.sort_by_key(|action| std::cmp::Reverse(action.at));
        Ok(found)
    }

    fn offered(&mut self, action: &Action) -> Result<bool, Error> {
        let recorded: HashSet<&Document> = action.heads.iter().map(|(at, _)| at).collect();
        let mut changed = action.changes.iter();
        match changed.all(|(document, _)| recorded.contains(document)) {
            true => Ok(!content_purged(action)),
            false => self.kept(action),
        }
    }

    pub(crate) fn kept(&mut self, action: &Action) -> Result<bool, Error> {
        if content_purged(action) {
            return Ok(false);
        }
        let mut unread = None;
        for (document, hash) in &action.changes {
            match self.held(document) {
                Ok(doc) => {
                    if doc.is_none_or(|doc| doc.get_change_meta_by_hash(hash).is_none()) {
                        return Ok(false);
                    }
                }
                Err(error) => unread = Some(error),
            }
        }
        unread.map_or(Ok(true), Err)
    }

    pub(crate) fn part_of(
        &mut self,
        document: &Document,
        hashes: &[automerge::ChangeHash],
    ) -> Result<Option<Part>, Error> {
        let doc = self.doc(document)?;
        let mut reading = Reading::default();
        let paths: HashSet<Vec<String>> = hashes
            .iter()
            .flat_map(|hash| written_within(doc, hash, &mut reading))
            .collect();
        let under = |map: &str| -> HashSet<String> {
            paths
                .iter()
                .filter(|path| path.first().is_some_and(|key| key == map))
                .filter_map(|path| path.get(1).cloned())
                .collect()
        };
        Ok(match document {
            Document::Workspace => {
                let (mut entries, areas) = (under(TABLES), under(AREAS));
                if !areas.is_empty() {
                    let tables = model::children(doc, TABLES).into_iter();
                    entries.extend(tables.filter_map(|(id, table)| {
                        let area = model::string(doc, &table, AREA)?;
                        areas.contains(&area).then_some(id)
                    }));
                }
                Some(Part::Entries(entries))
            }
            Document::Area(_) => paths
                .iter()
                .all(|path| path.first().is_some_and(|key| key == PAGES))
                .then(|| Part::Entries(under(PAGES))),
            Document::Page(_) => {
                let mut blocks = under(BLOCKS);
                if paths
                    .iter()
                    .all(|path| path.len() == 3 && path[0] == BLOCKS && path[2] == TEXT)
                {
                    let blocks = blocks.iter().map(|id| BlockId::stored(id)).collect();
                    return Ok(Some(Part::Texts(blocks)));
                }
                for view in under(VIEWS) {
                    let shown = model::live(doc, VIEWS, &view);
                    blocks.extend(shown.and_then(|shown| model::string(doc, &shown, BLOCK)));
                    blocks.insert(view);
                }
                Some(Part::Entries(blocks))
            }
            Document::Table(table) => {
                let left = |path: &[String]| crate::row_move::moved_row(path.get(2)?);
                let within = |path: &Vec<String>| {
                    path.len() > 2
                        && path[0] == BLOCKS
                        && path[1] == table.as_str()
                        && (path.len() > 3 && path[2] == ROWS || left(path).is_some())
                };
                let counted = |path: &Vec<String>| {
                    path.len() == 3
                        && path[1] == table.as_str()
                        && crate::numbering::is_number(&path[2])
                };
                let paths: Vec<_> = paths.iter().filter(|path| !counted(path)).collect();
                if !paths.iter().all(|path| within(path)) {
                    return Ok(None);
                }
                let rows: HashSet<RowId> = paths
                    .iter()
                    .map(|path| left(path).unwrap_or_else(|| RowId::stored(&path[3])))
                    .collect();
                let rows = rows.into_iter().collect();
                let first = self.first_field(table)?;
                let named = paths
                    .iter()
                    .any(|path| match path.get(4).map(String::as_str) {
                        Some(SORT) => false,
                        Some(key) if beside_cell(key).is_some() || is_mark_key(key) => false,
                        Some(CELLS) => path.get(5).is_none_or(|key| {
                            first.as_ref().map(FieldId::as_str) == Some(field_of(key))
                        }),
                        _ => true,
                    });
                Some(Part::Rows {
                    rows,
                    named,
                    read: Default::default(),
                })
            }
            Document::App(_) | Document::Source(_) | Document::Code(_) | Document::Comments(_) => {
                None
            }
        })
    }

    pub(crate) fn indexed(
        &mut self,
        documents: &[Document],
        parts: &Parts,
    ) -> Result<Listed, Error> {
        let mut held = Listed::default();
        for document in documents {
            let part = parts.get(document);
            if matches!(part, Some(Part::Texts(_))) {
                continue;
            }
            match document {
                Document::Table(table) if let Some(Part::Rows { rows, .. }) = part => {
                    if self.table_name(table)?.is_some() {
                        let (_, index) = self.table_index(table)?;
                        for row in index.named(rows) {
                            held.row(table, row);
                        }
                    }
                }
                Document::Page(page) => {
                    for view in self.views(page, 0, usize::MAX)? {
                        if !holds(part, view.block.as_str()) {
                            continue;
                        }
                        match view.kind {
                            BlockKind::Section
                            | BlockKind::Code
                            | BlockKind::Math
                            | BlockKind::Conversation => {
                                held.ids
                                    .insert((crate::Found::Text, view.block.to_string()));
                            }
                            BlockKind::Media => {
                                held.ids
                                    .insert((crate::Found::Media, view.block.to_string()));
                            }
                            _ => {}
                        }
                    }
                }
                Document::Area(area) if self.area_lives(area)? => {
                    for page in self.pages(area)? {
                        if holds(part, page.id.as_str()) {
                            held.page(page.id, None);
                        }
                    }
                    let sources = crate::source::live_ids(self.doc(document)?);
                    held.ids
                        .extend(sources.into_iter().map(|id| (crate::Found::Source, id)));
                }
                Document::Table(table) => self.hold_rows(table, &mut held)?,
                Document::Area(_)
                | Document::App(_)
                | Document::Source(_)
                | Document::Code(_)
                | Document::Comments(_) => {}
                Document::Workspace => {
                    for table in self.every_table()? {
                        if holds(part, table.id.as_str()) {
                            held.ids.insert((crate::Found::Table, table.id.to_string()));
                            self.hold_rows(&table.id, &mut held)?;
                        }
                    }
                }
            }
        }
        Ok(held)
    }

    fn hold_rows(&mut self, table: &BlockId, held: &mut Listed) -> Result<(), Error> {
        if self.table_name(table)?.is_some() {
            for row in &self.table_index(table)?.1.rows {
                held.row(table, row);
            }
        }
        Ok(())
    }

    pub(crate) fn reread(&mut self, document: &Document, part: Option<&Part>) -> Result<(), Error> {
        let Some(loaded) = self.docs.get_mut(document) else {
            return Ok(());
        };
        match (part, document) {
            (Some(Part::Texts(_)), _) => {}
            (Some(Part::Whole(cleared)), _)
                if cleared.replace(Some(loaded.doc.pending_ops()))
                    == Some(loaded.doc.pending_ops()) => {}
            (Some(Part::Rows { rows, read, .. }), Document::Table(table)) => {
                if let Some(known) = loaded.databases.get_mut(table) {
                    let version = |stamp| (loaded.doc.pending_ops(), rows.len(), stamp);
                    if read.get() != Some(version(known.stamp)) {
                        known.reread(&loaded.doc, table, rows)?;
                        read.set(Some(version(known.stamp)));
                    }
                }
            }
            _ => {
                loaded.order = None;
                loaded.databases.clear();
            }
        }
        Ok(())
    }

    pub(crate) fn reindex(
        &mut self,
        documents: &[Document],
        before: Listed,
        parts: &Parts,
    ) -> Result<(Vec<Changed>, Vec<IndexWrite>), Error> {
        let mut changed = Vec::new();
        let mut index = Vec::new();
        for document in documents {
            let part = parts.get(document);
            self.reread(document, part)?;
            self.changes_of(document, part, &mut changed, &mut index)?;
        }
        if self.touches_capabilities(documents) {
            changed.push(Changed::Capabilities);
        }
        let after = self.indexed(documents, parts)?;
        for (found, id) in before.ids.difference(&after.ids) {
            if *found == crate::Found::Page {
                index.extend(self.unindexed_page(&PageId::stored(id))?);
            } else {
                index.extend(unindexed(&mut self.store, *found, id)?);
            }
        }
        for (found, id) in before.ids.symmetric_difference(&after.ids) {
            if *found == crate::Found::Source {
                changed.extend(self.drawn_from(&SourceId::stored(id)));
            }
        }
        for page in after.pages.keys() {
            if after.holds_anew(page, &before) {
                index.extend(self.page_text(page)?);
                changed.extend(self.reckoned(page)?);
            }
        }
        for page in before.without(&after) {
            index.extend(self.uncommented(page)?);
            changed.extend(self.reckoned(page)?);
        }
        for (page, table) in &after.pages {
            let was = before.pages.get(page);
            if was != Some(table) {
                index.extend(self.comment_writes(page, None)?);
                if was.is_none() {
                    changed.extend(self.reckoned(page)?);
                }
            }
        }
        changed.dedup();
        Ok((changed, index))
    }

    pub(crate) fn reckoned(&mut self, page: &PageId) -> Result<Vec<Changed>, Error> {
        let views = match self.views(page, 0, usize::MAX) {
            Err(Error::NotFound) => Vec::new(),
            views => views?,
        };
        let read = [BlockKind::Chart, BlockKind::Calculation];
        let views = views.into_iter().filter(|view| read.contains(&view.kind));
        Ok(views
            .map(|view| Changed::Block(page.clone(), view.block))
            .collect())
    }

    fn rows_reindexed(
        &mut self,
        table: &BlockId,
        rows: &[RowId],
        named: bool,
    ) -> Result<Vec<IndexWrite>, Error> {
        let mut index = self.row_writes(table, Some(rows))?;
        if named {
            let changed = rows.iter().cloned().collect();
            for linker in self.row_linkers(table, &changed)? {
                let linking = self.linking_rows(&linker, table, Some(&changed))?;
                index.extend(self.row_writes(&linker, Some(&linking))?);
            }
        }
        Ok(index)
    }

    pub(crate) fn changes_of(
        &mut self,
        document: &Document,
        part: Option<&Part>,
        changed: &mut Vec<Changed>,
        index: &mut Vec<IndexWrite>,
    ) -> Result<(), Error> {
        match document {
            Document::Workspace => {
                changed.extend([
                    Changed::Workspace,
                    Changed::Areas,
                    Changed::Tables,
                    Changed::Apps,
                    Changed::Automations,
                    Changed::Roles,
                    Changed::Proposals,
                    Changed::Templates,
                ]);
                let mut whole = HashSet::new();
                if let Some(Part::Entries(ids)) = part {
                    for id in ids {
                        whole.extend(self.link_dependents(&BlockId::stored(id))?);
                    }
                }
                for table in self.every_table()? {
                    if table.template.is_none() && holds(part, table.id.as_str()) {
                        index.push(table_entry(&table.id, Some(&table.name)));
                        index.extend(self.rows_anew(&table.id)?);
                    } else if whole.contains(&table.id) {
                        index.extend(self.rows_anew(&table.id)?);
                    }
                    changed.push(Changed::Table(table.id));
                }
            }
            Document::Area(area) => {
                changed.extend([Changed::Pages(area.clone()), Changed::Templates]);
                if !self.area_lives(area)? {
                    return Ok(());
                }
                for page in self.pages(area)? {
                    if holds(part, page.id.as_str()) {
                        index.push(page_entry(&page.id, &page.title));
                    }
                }
                let ids = crate::source::live_ids(self.doc(document)?);
                for id in ids {
                    index.push(self.source_index(&SourceId::stored(&id)));
                }
            }
            Document::Source(source) => {
                if let Ok(area) = self.area_holding(SOURCES, source.as_str()) {
                    changed.extend(area.map(Changed::Pages));
                    index.push(self.source_index(source));
                }
            }
            Document::Page(page) => {
                changed.push(Changed::Views(page.clone()));
                let (blocks, texts) = match part {
                    Some(Part::Texts(blocks)) => (blocks.clone(), blocks.clone()),
                    _ => {
                        let views = self.views(page, 0, usize::MAX)?.into_iter();
                        let mut blocks: Vec<BlockId> = views.map(|view| view.block).collect();
                        let mut texts = self.text_blocks(page)?;
                        blocks.retain(|block| holds(part, block.as_str()));
                        texts.retain(|block| holds(part, block.as_str()));
                        (blocks, texts)
                    }
                };
                changed.extend(
                    blocks
                        .into_iter()
                        .map(|block| Changed::Block(page.clone(), block)),
                );
                let texts = texts.into_iter().map(|block| (page.clone(), block));
                index.extend(self.block_entries(texts)?);
                if !matches!(part, Some(Part::Texts(_)))
                    && self.page_lives(page)?
                    && !self.is_closed(page)?
                {
                    index.push(self.view_entry(page)?);
                }
            }
            Document::App(app) => changed.push(Changed::App(app.clone())),
            Document::Code(_) => {}
            Document::Comments(page) => {
                if self.page_lives(page)? {
                    changed.push(self.comments_changed(page)?);
                    index.extend(self.comment_writes(page, None)?);
                }
            }
            Document::Table(table) => {
                changed.extend([Changed::Tables, Changed::Templates]);
                changed.push(Changed::Table(table.clone()));
                if let Some(Part::Rows { rows, named, .. }) = part {
                    index.extend(self.rows_reindexed(table, rows, *named)?);
                    return Ok(());
                }
                index.extend(self.rows_anew(table)?);
                for dependent in self.link_dependents(table)? {
                    index.extend(self.rows_anew(&dependent)?);
                }
            }
        }
        Ok(())
    }
}
