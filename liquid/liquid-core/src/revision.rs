use std::collections::{HashMap, HashSet};

use crate::run_history::{parts_of, run_of};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::workspace_index::{page_entry, table_entry, unindexed};
use crate::{
    Action, ActionId, Actor, BlockId, BlockKind, Changed, Document, Error, IndexWrite, Mutation,
    Operation, Origin, PageId, Permission, Purge, RevertKind, SourceId,
};

pub const TYPING_PAUSE_MS: i64 = 3_000;

pub const SAVE_POINT_GAP_MS: i64 = 300_000;

pub(crate) const HISTORY_BATCH: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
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

#[derive(Clone, Debug, PartialEq, Eq)]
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entries {
    pub entries: Vec<Entry>,
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub after: ActionId,
    pub at: i64,
    pub actor: Actor,
    pub save_point: bool,
}

fn typing(action: &Action) -> Option<&BlockId> {
    match &action.operation {
        Operation::Mutation(
            Mutation::EditText { block, .. } | Mutation::SetCodeText { code: block, .. },
        ) => Some(block),
        Operation::Mutation(Mutation::EditSection { block, edits, .. })
            if edits.iter().all(crate::SectionEdit::typing) =>
        {
            Some(block)
        }
        _ => None,
    }
}

pub(crate) fn together(newer: &Action, older: &Action) -> bool {
    newer.actor == older.actor
        && typing(newer).is_some()
        && typing(newer) == typing(older)
        && newer.at - older.at <= TYPING_PAUSE_MS
}

fn undone(newest_first: &[Action]) -> HashSet<ActionId> {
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

fn page_of(action: &Action) -> Option<PageId> {
    action
        .changes
        .iter()
        .find_map(|(document, _)| match document {
            Document::Page(page) => Some(page.clone()),
            _ => None,
        })
}

fn quoted(name: &str) -> String {
    format!("“{}”", if name.is_empty() { "Untitled" } else { name })
}

fn purged_title(kind: &str) -> &'static str {
    match kind {
        "EditText" | "AddSection" | "EditSection" | "BreakSection" | "JoinSection" => "Edited text",
        "SetCell" | "SetCells" | "AddRow" | "RemoveRow" | "MoveRow" => "Changed rows",
        "AddSource"
        | "RenameSource"
        | "RemoveSource"
        | "MoveSource"
        | "AddRepositories"
        | "ChangeRepository"
        | "FollowRepositoryRename"
        | "AddSourceTab"
        | "UpdateSourceTab"
        | "MoveSourceTab"
        | "RemoveSourceTab" => "Changed a Source",
        "AddField" | "RenameField" | "RemoveField" | "SetFieldFormula" | "AddOption"
        | "SetOption" | "RemoveOption" | "SetFieldKind" | "SetFieldFormat" => "Changed fields",
        "Proposed" | "Denied" => "Proposal",
        _ => "Changed a Block",
    }
}

impl<S: Store> Workspace<S> {
    pub fn entries(&mut self, query: &EntryQuery) -> Result<Entries, Error> {
        let documents = match &query.page {
            Some(page) => Some(self.page_documents(page)?),
            None => None,
        };
        let pending: HashSet<ActionId> = self
            .store
            .reviews()?
            .into_iter()
            .map(|action| action.id)
            .collect();
        let mut listed: Vec<Action> = Vec::new();
        let mut runs: HashSet<ActionId> = HashSet::new();
        if let Some(before) = &query.before {
            let newer = self.reaching(std::slice::from_ref(before))?;
            let end = newer.iter().position(|action| action.id == *before);
            for action in newer.iter().take(end.map_or(0, |end| end + 1)) {
                let within = |documents: &Vec<Document>| {
                    let mut changes = action.changes.iter();
                    changes.any(|(document, _)| documents.contains(document))
                };
                if let Some(run) = run_of(action)
                    && !runs.contains(run)
                    && documents.as_ref().is_none_or(within)
                    && self.listed(query, &pending, action)
                {
                    runs.insert(run.clone());
                }
            }
        }
        let mut before = query.before.clone();
        let mut starts = 0;
        let mut reviewed = 0;
        while starts <= query.limit {
            let page = match &documents {
                Some(documents) => {
                    self.store
                        .history_of(documents, before.as_ref(), HISTORY_BATCH)?
                }
                None => self.store.history(before.as_ref(), HISTORY_BATCH)?,
            };
            let Some(last) = page.last() else {
                break;
            };
            before = Some(last.id.clone());
            for action in page {
                reviewed += usize::from(pending.contains(&action.id));
                let known = run_of(&action).is_some_and(|run| runs.contains(run));
                if known || !self.listed(query, &pending, &action) {
                    continue;
                }
                runs.extend(run_of(&action).cloned());
                if listed.last().is_none_or(|newer| !together(newer, &action)) {
                    starts += 1;
                }
                listed.push(action);
            }
            if query.to_review && query.before.is_none() && reviewed == pending.len() {
                break;
            }
        }
        let mut needed: Vec<ActionId> = listed.iter().filter_map(run_of).cloned().collect();
        needed.extend(listed.last().map(|action| action.id.clone()));
        let recent = self.reaching(&needed)?;
        let undone = undone(&recent);
        let mut parts = parts_of(recent.iter());
        let known: HashMap<ActionId, Action> = recent
            .into_iter()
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
        let mut entries: Vec<Entry> = Vec::new();
        let mut more = false;
        let mut last: Option<Action> = None;
        for action in listed {
            let joins = last.as_ref().is_some_and(|newer| {
                together(newer, &action)
                    && undone.contains(&newer.id) == undone.contains(&action.id)
            });
            if joins && let Some(entry) = entries.last_mut() {
                if pending.contains(&action.id) {
                    entry.review = Some(crate::ReviewState::ToReview);
                }
                entry.actions.push(action.id.clone());
                entry.cursor = action.id.clone();
                last = Some(action);
                continue;
            }
            if entries.len() == query.limit {
                more = true;
                break;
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
                    if self.area_of_source(source).is_err()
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
            let all_undone = run.iter().all(|part| undone.contains(&part.id));
            run.retain(|part| all_undone || !undone.contains(&part.id));
            let filled = self.filled_title(&run);
            entries.push(Entry {
                actions: run.iter().rev().map(|part| part.id.clone()).collect(),
                cursor: action.id.clone(),
                at: action.at,
                actor: action.actor.clone(),
                approver: action.approver.clone(),
                quiet: action.quiet,
                origin: action.origin.clone(),
                permission: action.permission.clone(),
                title: match filled {
                    Some(filled) => filled,
                    None => self.title(&action.operation, &titles, &known),
                },
                page: page_of(&action),
                undone: all_undone,
                revertable: !all_undone
                    && run.iter().all(|part| {
                        revertable(part) && !part.changes.is_empty() && self.kept(part)
                    }),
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
            });
            last = Some(action);
        }
        Ok(Entries { entries, more })
    }

    fn listed(&mut self, query: &EntryQuery, pending: &HashSet<ActionId>, action: &Action) -> bool {
        let actor = query.actor.as_ref();
        let origin = query.origin.as_ref();
        actor.is_none_or(|actor| *actor == action.actor)
            && origin.is_none_or(|origin| *origin == action.origin)
            && (!query.agents || crate::by_agent(&action.actor))
            && (!query.to_review || pending.contains(&action.id))
            && query
                .block
                .as_ref()
                .is_none_or(|block| self.touches_block(action, block))
    }

    pub fn later_change(&mut self, ids: &[ActionId]) -> Result<Option<(ActionId, String)>, Error> {
        let recent = self.reaching(ids)?;
        let Some(oldest) = recent.iter().rposition(|action| ids.contains(&action.id)) else {
            return Ok(None);
        };
        let mut undoes: HashMap<Document, HashSet<(automerge::ObjId, String)>> = HashMap::new();
        for (document, hash) in recent
            .iter()
            .filter(|action| ids.contains(&action.id))
            .flat_map(|action| &action.changes)
        {
            let doc = self.doc(document)?;
            let Some(change) = doc.get_change_by_hash(hash) else {
                continue;
            };
            let deps = change.deps().to_vec();
            let keys = crate::patch::touched(&doc.diff(&deps, &[*hash]));
            undoes.entry(document.clone()).or_default().extend(keys);
        }
        for action in recent[..oldest].iter().rev() {
            if ids.contains(&action.id) {
                continue;
            }
            for (document, hash) in &action.changes {
                let Some(keys) = undoes.get(document) else {
                    continue;
                };
                let doc = self.doc(document)?;
                let Some(change) = doc.get_change_by_hash(hash) else {
                    continue;
                };
                let deps = change.deps().to_vec();
                if crate::patch::touched(&doc.diff(&deps, &[*hash]))
                    .iter()
                    .any(|key| keys.contains(key))
                {
                    let titles = self.page_titles()?;
                    let known: HashMap<ActionId, Action> = recent
                        .iter()
                        .map(|action| (action.id.clone(), action.clone()))
                        .collect();
                    let title = self.title(&action.operation, &titles, &known);
                    return Ok(Some((action.id.clone(), title)));
                }
            }
        }
        Ok(None)
    }

    pub(crate) fn title(
        &mut self,
        operation: &Operation,
        titles: &HashMap<PageId, String>,
        known: &HashMap<ActionId, Action>,
    ) -> String {
        let page = |page: &PageId| quoted(titles.get(page).map_or("", String::as_str));
        let table = |this: &mut Self, table: &BlockId| match this.any_table_name(table) {
            Some(name) => quoted(&name),
            None => "a deleted Table".into(),
        };
        match operation {
            Operation::Proposed { description, .. } => format!("Proposed: {description}"),
            Operation::Denied { description, .. } => format!("Denied: {description}"),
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
                Some(name) => format!("Deleted the earlier versions of {}", quoted(&name)),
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
                let name = self
                    .automations()
                    .ok()
                    .and_then(|all| all.into_iter().find(|kept| kept.id == *automation))
                    .map(|kept| kept.setup.name);
                format!(
                    "{} {}",
                    if stopped.is_some() { "Stopped" } else { "Ran" },
                    name.map_or("an Automation".into(), |name| quoted(&name))
                )
            }
            Operation::Revert { reverted, kind } => {
                let mut first = reverted.first().and_then(|id| known.get(id)).cloned();
                if let (
                    RevertKind::Redo,
                    Some(Action {
                        operation:
                            Operation::Revert {
                                kind: RevertKind::Undo,
                                reverted: undone,
                            },
                        ..
                    }),
                ) = (kind, &first)
                {
                    first = undone.first().and_then(|id| known.get(id)).cloned();
                }
                let parts: Vec<Action> = (reverted.iter())
                    .filter_map(|id| known.get(id).cloned())
                    .collect();
                let what = match (self.filled_title(&parts), first) {
                    (Some(filled), _) => filled,
                    (None, Some(first)) => self.title(&first.operation, titles, known),
                    (None, None) => "a change".into(),
                };
                match kind {
                    RevertKind::Revert => format!("Reverted: {what}"),
                    RevertKind::Undo => format!("Undo: {what}"),
                    RevertKind::Redo => format!("Redo: {what}"),
                }
            }
            Operation::Mutation(mutation) => match mutation {
                Mutation::CreateArea { name, .. } => format!("Created the area {}", quoted(name)),
                Mutation::RenameArea { name, .. } => format!("Renamed an area to {}", quoted(name)),
                Mutation::CreateApp { .. } => "Created an App".into(),
                Mutation::AddAppView { .. } => "Added an App View".into(),
                Mutation::SetAppDraftFile { .. }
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
                Mutation::RenameWorkspace { .. } | Mutation::SetWorkspaceIcon { .. } => {
                    "Renamed the Workspace".into()
                }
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
                Mutation::CreatePageFrom { template, .. } => {
                    format!("Created a Page from {}", page(template))
                }
                Mutation::DeletePage { page: on } => match self.any_page(on) {
                    Some((_, name)) => format!("Deleted the Page {}", quoted(&name)),
                    None => "Deleted a Page".into(),
                },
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
                Mutation::SetPageIcon { page, .. } => match titles.get(page) {
                    Some(title) => format!("Changed the icon of {}", quoted(title)),
                    None => "Changed a Page's icon".into(),
                },
                Mutation::AddSource { name, .. } => format!("Added the Source {}", quoted(name)),
                Mutation::RenameSource { name, .. } => {
                    format!("Renamed a Source to {}", quoted(name))
                }
                Mutation::RemoveSource { source } => match self.any_source_name(source) {
                    Some(name) => format!("Removed the Source {}", quoted(&name)),
                    None => "Removed a Source".into(),
                },
                Mutation::MoveSource { source, .. } => match self.any_source_name(source) {
                    Some(name) => format!("Moved the Source {}", quoted(&name)),
                    None => "Moved a Source".into(),
                },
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
                | Mutation::SetCodeLanguage { page: on, .. } => {
                    format!("Edited text on {}", page(on))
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
                | Mutation::AddConversationBlock { page: on, .. } => {
                    format!("Added a Block to {}", page(on))
                }
                Mutation::FollowConversationTitle { page: on, .. } => {
                    format!("Followed a conversation's title on {}", page(on))
                }
                Mutation::SetChart { page: on, .. }
                | Mutation::SetConversation { page: on, .. }
                | Mutation::SetConversationHeight { page: on, .. }
                | Mutation::AddLine { page: on, .. }
                | Mutation::SetLine { page: on, .. }
                | Mutation::RemoveLine { page: on, .. }
                | Mutation::SetDrawingStyle { page: on, .. }
                | Mutation::EditDrawing { page: on, .. }
                | Mutation::AddTab { page: on, .. }
                | Mutation::RenameTab { page: on, .. }
                | Mutation::SetTabLayout { page: on, .. }
                | Mutation::SetTabGroup { page: on, .. }
                | Mutation::SetTabGroupUnit { page: on, .. }
                | Mutation::SetTabWeek { page: on, .. }
                | Mutation::SetTabCards { page: on, .. }
                | Mutation::SetTabDate { page: on, .. }
                | Mutation::SetTabSort { page: on, .. }
                | Mutation::SetTabFilter { page: on, .. }
                | Mutation::SetTabTotal { page: on, .. }
                | Mutation::SetTabFolded { page: on, .. }
                | Mutation::MoveTab { page: on, .. }
                | Mutation::RemoveTab { page: on, .. }
                | Mutation::RenameView { page: on, .. } => {
                    format!("Changed a Block on {}", page(on))
                }
                Mutation::AddDatabaseBlock { name, .. } | Mutation::CreateTable { name, .. } => {
                    format!("Created the Table {}", quoted(name))
                }
                Mutation::DuplicateTable { table: from, .. } => {
                    format!("Duplicated the Table {}", table(self, from))
                }
                Mutation::AddTableView {
                    table: shown,
                    page: on,
                    ..
                } => {
                    format!("Added a View of {} to {}", table(self, shown), page(on))
                }
                Mutation::SetViewTable {
                    page: on,
                    table: to,
                    ..
                } => {
                    format!(
                        "Changed the Table of a View on {} to {}",
                        page(on),
                        table(self, to)
                    )
                }
                Mutation::DeleteTable { block } => {
                    format!("Deleted the Table {}", table(self, block))
                }
                Mutation::RenameDatabase { name, .. } => {
                    format!("Renamed a Table to {}", quoted(name))
                }
                Mutation::SetTableIcon { block, .. } => {
                    format!("Changed the icon of {}", table(self, block))
                }
                Mutation::AddField { block, .. }
                | Mutation::RenameField { block, .. }
                | Mutation::SetFieldFormula { block, .. }
                | Mutation::SetFieldLink { block, .. }
                | Mutation::RemoveField { block, .. }
                | Mutation::AddOption { block, .. }
                | Mutation::SetOption { block, .. }
                | Mutation::RemoveOption { block, .. }
                | Mutation::SetFieldKind { block, .. }
                | Mutation::SetFieldFormat { block, .. } => {
                    format!("Changed the fields of {}", table(self, block))
                }
                Mutation::AddRow { block, .. } => format!("Added a row to {}", table(self, block)),
                Mutation::RemoveRow { block, .. } => {
                    format!("Deleted a row of {}", table(self, block))
                }
                Mutation::MoveRow { block, .. } => format!("Moved a row of {}", table(self, block)),
                Mutation::SetCell { block, .. } | Mutation::SetFirstCell { block, .. } => {
                    format!("Changed a cell of {}", table(self, block))
                }
                Mutation::SetCells { block, .. } => {
                    format!("Changed cells of {}", table(self, block))
                }
                Mutation::SetOutsideRow { block, state, .. } => {
                    let what = match state {
                        crate::OutsideState::Passed => "Checked a row from outside in",
                        crate::OutsideState::LetThrough => "Let a held back row through in",
                        _ => "Held back a row from outside in",
                    };
                    format!("{what} {}", table(self, block))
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
                    format!("Protected {}", table(self, protected))
                }
                Mutation::UnprotectTable { table: protected } => {
                    format!("Stopped protecting {}", table(self, protected))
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
                Mutation::ProtectSource { .. } => "Protected a Source".into(),
                Mutation::UnprotectSource { .. } => "Stopped protecting a Source".into(),
                Mutation::RequestAgentGrant { .. } => "Asked for an agent thread's access".into(),
                Mutation::AllowAgentGrant { .. } => "Allowed an agent thread".into(),
                Mutation::DenyAgentGrant { .. } => "Denied an agent thread's access".into(),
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
                | Mutation::SetTools { .. }
                | Mutation::SetDefaultSet { .. }
                | Mutation::NewCli { .. }
                | Mutation::EditCli { .. }
                | Mutation::DeleteCli { .. }
                | Mutation::NewFolder { .. }
                | Mutation::RenameFolder { .. }
                | Mutation::DeleteFolder { .. }
                | Mutation::MoveToFolder { .. }
                | Mutation::SkipVersion { .. }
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

    pub(crate) fn view_tables(
        &mut self,
        kind: BlockKind,
        block: &BlockId,
    ) -> Result<Vec<BlockId>, Error> {
        match kind {
            BlockKind::Database => Ok(vec![block.clone()]),
            BlockKind::App => self.app_tables(block),
            _ => Ok(Vec::new()),
        }
    }

    pub(crate) fn page_documents(&mut self, page: &PageId) -> Result<Vec<Document>, Error> {
        let mut documents = vec![Document::Page(page.clone())];
        for view in self.views(page, 0, usize::MAX)? {
            if view.kind == BlockKind::App {
                documents.push(Document::App(view.block.clone()));
            }
            for table in self.view_tables(view.kind, &view.block)? {
                let table = Document::Table(table);
                if !documents.contains(&table) {
                    documents.push(table);
                }
            }
        }
        Ok(documents)
    }

    pub(crate) fn readable_after(&mut self, actions: &[ActionId]) -> Result<(), Error> {
        if self.store.unreadable_after(actions)? {
            return Err(Error::Storage(
                "a change from a newer Liquid lies after this point".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn reverted(&mut self, id: &ActionId) -> Result<bool, Error> {
        let recent = self.reaching(std::slice::from_ref(id))?;
        Ok(undone(&recent).contains(id))
    }

    pub(crate) fn reaching(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        let mut all: Vec<Action> = Vec::new();
        let mut missing: HashSet<&ActionId> = ids.iter().collect();
        while !missing.is_empty() {
            let page = self
                .store
                .history(all.last().map(|action| &action.id), HISTORY_BATCH)?;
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
        let recent = self.reaching(ids)?;
        let mut found: Vec<Action> = recent
            .into_iter()
            .filter(|action| ids.contains(&action.id))
            .collect();
        if found.len() != ids.len() {
            return Err(Error::NotFound);
        }
        found.sort_by_key(|action| std::cmp::Reverse(action.at));
        Ok(found)
    }

    pub(crate) fn kept(&mut self, action: &Action) -> bool {
        action.changes.iter().all(|(document, hash)| {
            self.doc(document)
                .ok()
                .and_then(|doc| doc.get_change_by_hash(hash))
                .is_some()
        })
    }

    pub(crate) fn indexed(
        &mut self,
        documents: &[Document],
    ) -> Result<Vec<(crate::Found, String)>, Error> {
        let mut ids = Vec::new();
        for document in documents {
            match document {
                Document::Page(page) => {
                    for view in self.views(page, 0, usize::MAX)? {
                        match view.kind {
                            BlockKind::Section
                            | BlockKind::Code
                            | BlockKind::Math
                            | BlockKind::Conversation => {
                                ids.push((crate::Found::Text, view.block.to_string()));
                            }
                            BlockKind::Media => {
                                ids.push((crate::Found::Media, view.block.to_string()));
                            }
                            _ => {}
                        }
                    }
                }
                Document::Area(area) => {
                    for page in self.pages(area)? {
                        ids.push((crate::Found::Page, page.id.to_string()));
                    }
                    let sources = crate::source::live_ids(self.doc(document)?);
                    ids.extend(sources.into_iter().map(|id| (crate::Found::Source, id)));
                }
                Document::Table(table) => ids.extend(self.row_keys(table)?),
                Document::App(_) | Document::Source(_) | Document::Code(_) => {}
                Document::Workspace => {
                    for table in self.tables()? {
                        ids.push((crate::Found::Table, table.id.to_string()));
                        ids.extend(self.row_keys(&table.id)?);
                    }
                }
            }
        }
        Ok(ids)
    }

    pub(crate) fn reindex(
        &mut self,
        documents: &[Document],
        before: Vec<(crate::Found, String)>,
    ) -> Result<(Vec<Changed>, Vec<IndexWrite>), Error> {
        let mut changed = Vec::new();
        let mut index = Vec::new();
        for document in documents {
            if let Some(loaded) = self.docs.get_mut(document) {
                loaded.order = None;
                loaded.databases.clear();
            }
            self.changes_of(document, &mut changed, &mut index)?;
        }
        if self.touches_capabilities(documents) {
            changed.push(Changed::Capabilities);
        }
        let after = self.indexed(documents)?;
        for (found, id) in &before {
            if after.contains(&(*found, id.clone())) {
                continue;
            }
            index.extend(unindexed(&mut self.store, *found, id)?);
            if *found == crate::Found::Page {
                index.extend(self.unindexed_page(&PageId::stored(id))?);
            }
        }
        for (found, id) in &after {
            if *found == crate::Found::Page && !before.contains(&(*found, id.clone())) {
                index.extend(self.page_text(&PageId::stored(id))?);
            }
        }
        changed.dedup();
        Ok((changed, index))
    }

    pub(crate) fn changes_of(
        &mut self,
        document: &Document,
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
                ]);
                for table in self.tables()? {
                    index.push(table_entry(&table.id, Some(&table.name)));
                    index.extend(self.row_writes(&table.id, None)?);
                    changed.push(Changed::Table(table.id));
                }
            }
            Document::Area(area) => {
                changed.push(Changed::Pages(area.clone()));
                for page in self.pages(area)? {
                    index.push(page_entry(&page.id, &page.title));
                }
                let ids = crate::source::live_ids(self.doc(document)?);
                for id in ids {
                    index.push(self.source_index(&SourceId::stored(&id)));
                }
            }
            Document::Source(source) => {
                if let Ok(area) = self.area_holding_source(source) {
                    changed.push(Changed::Pages(area));
                }
                index.push(self.source_index(source));
            }
            Document::Page(page) => {
                changed.push(Changed::Views(page.clone()));
                for view in self.views(page, 0, usize::MAX)? {
                    changed.push(Changed::Block(page.clone(), view.block));
                }
                if self.area_of(page).is_ok() {
                    index.extend(self.page_text(page)?);
                }
            }
            Document::App(app) => changed.push(Changed::App(app.clone())),
            Document::Code(_) => {}
            Document::Table(table) => {
                changed.push(Changed::Tables);
                changed.push(Changed::Table(table.clone()));
                index.extend(self.row_writes(table, None)?);
                for dependent in self.link_dependents(table)? {
                    index.extend(self.row_writes(&dependent, None)?);
                }
            }
        }
        Ok(())
    }
}
