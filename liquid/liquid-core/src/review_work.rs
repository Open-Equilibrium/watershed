use std::collections::{HashMap, HashSet};

use automerge::{AutoCommit, ChangeHash};

use crate::database::{FIELDS, OPTIONS, ROWS};
use crate::model::{self, APP, AREAS, BLOCK, BLOCKS, PAGES, TABLE, VIEWS};
use crate::review_lines::{add_actor, thread_of};
use crate::review_stand::{Path, cell_of, is_aside, is_shown_over, of_cell, value_in};
use crate::revision::batch_after;
use crate::revision_changes::written_paths;
use crate::revision_undo::left_standing;
use crate::row_page::id_of;
use crate::run_history::run_of;
use crate::store::Store;
use crate::tab::TABS;
use crate::workspace::Workspace;
use crate::{Action, ActionId, Actor, BlockId, Document, Error, Operation, PageId, RowId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkedOn {
    Field,
    Kind,
    Option,
    Row,
    Table,
    Block,
    View,
    Tab,
    App,
    Page,
    Area,
}

pub(crate) type Place = (Document, Path);
type Written = Vec<(Document, ChangeHash, Vec<Path>)>;

struct Later {
    at: usize,
    by: Actor,
    written: Written,
}

pub(crate) struct Since {
    pub(crate) chosen: Vec<(usize, Action)>,
    later: Vec<Later>,
}

#[derive(Default)]
pub(crate) struct Over {
    pub(crate) places: usize,
    pub(crate) lost: usize,
    pub(crate) by: Vec<Actor>,
}

pub(crate) fn is_agent(by: &Actor) -> bool {
    matches!(thread_of(by), Actor::Agent { .. })
}

fn place_of(path: &[String]) -> Path {
    cell_of(path).map_or_else(|| path.to_vec(), |(_, field)| of_cell(path, field))
}

pub(crate) fn made(document: &Document, paths: &[Path]) -> Vec<(WorkedOn, Path)> {
    let mut made: Vec<(WorkedOn, Path)> = Vec::new();
    for path in paths {
        let keys: Vec<&str> = path.iter().map(String::as_str).collect();
        let on = match (document, keys.as_slice()) {
            (Document::Workspace, [AREAS, _]) => WorkedOn::Area,
            (Document::Area(_), [PAGES, _]) => WorkedOn::Page,
            (Document::Page(_), [BLOCKS, _]) => WorkedOn::Block,
            (Document::Page(_), [VIEWS, _]) => WorkedOn::View,
            (Document::Page(_), [VIEWS, _, TABS, _]) => WorkedOn::Tab,
            (Document::Table(_), [BLOCKS, _]) => WorkedOn::Table,
            (Document::Table(_), [BLOCKS, _, ROWS, _]) => WorkedOn::Row,
            (Document::Table(_), [BLOCKS, _, FIELDS, _]) => WorkedOn::Field,
            (Document::Table(_), [BLOCKS, _, FIELDS, _, OPTIONS, _]) => WorkedOn::Option,
            _ => continue,
        };
        made.push((on, path.clone()));
    }
    let every: HashSet<&Path> = made.iter().map(|(_, path)| path).collect();
    let inner = |path: &Path| (1..path.len()).any(|end| every.contains(&path[..end].to_vec()));
    let outer: Vec<bool> = made.iter().map(|(_, path)| !inner(path)).collect();
    let mut outer = outer.into_iter();
    made.retain(|_| outer.next().unwrap_or_default());
    made
}

pub(crate) fn page_of(on: WorkedOn, path: &[String]) -> Option<PageId> {
    match on {
        WorkedOn::Page => Some(PageId::stored(&path[1])),
        WorkedOn::Row => {
            let (table, row) = (BlockId::stored(&path[1]), RowId::stored(&path[3]));
            Some(id_of(&table, &row))
        }
        _ => None,
    }
}

pub(crate) fn shown_by(doc: &AutoCommit, document: &Document, view: &[String]) -> Option<Place> {
    let (_, view) = value_in(doc, view, None)?;
    let held = |key| model::string(doc, &view, key);
    let block = |id: String| vec![BLOCKS.to_owned(), id];
    let shown = held(BLOCK).map(|id| (document.clone(), block(id)));
    let table = || held(TABLE).map(|id| (Document::Table(BlockId::stored(&id)), block(id)));
    let app = || held(APP).map(|id| (Document::App(BlockId::stored(&id)), Path::new()));
    shown.or_else(table).or_else(app)
}

pub(crate) fn row_of(path: &[String]) -> Option<&[String]> {
    match path {
        [_, _, rows, _, ..] if rows == ROWS => Some(&path[..4]),
        _ => None,
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn since(&mut self, ids: &[ActionId]) -> Result<Since, Error> {
        let mut documents: Vec<Document> = Vec::new();
        for action in self.actions(ids)? {
            documents.extend(action.changes.iter().map(|(document, _)| document.clone()));
        }
        documents.sort_by_key(Document::key);
        documents.dedup();
        let mut missing: HashSet<&ActionId> = ids.iter().collect();
        let mut all: Vec<Action> = Vec::new();
        while !missing.is_empty() {
            let before = all.last().map(|action| action.id.clone());
            let limit = batch_after(all.len());
            let page = self.store.history_of(&documents, before.as_ref(), limit)?;
            if page.is_empty() {
                break;
            }
            for action in &page {
                missing.remove(&action.id);
            }
            all.extend(page);
        }
        let pending = self.store.review_ids()?.into_iter();
        let pending: HashSet<ActionId> = pending.collect();
        let standing: HashSet<ActionId> = left_standing(&all).into_iter().cloned().collect();
        let ids: HashSet<&ActionId> = ids.iter().collect();
        let oldest = all.iter().rposition(|action| ids.contains(&action.id));
        all.truncate(oldest.map_or(0, |at| at + 1));
        let documents: HashSet<Document> = documents.into_iter().collect();
        let (mut chosen, mut later) = (Vec::new(), Vec::new());
        for (at, action) in all.into_iter().enumerate() {
            let is_chosen = ids.contains(&action.id);
            if is_chosen || pending.contains(&action.id) {
                if is_chosen {
                    chosen.push((at, action));
                }
            } else if (standing.contains(&action.id) || run_of(&action).is_some())
                && !matches!(action.operation, Operation::Revert { .. })
            {
                let mut written = Written::new();
                for (document, hash) in &action.changes {
                    if documents.contains(document) {
                        let paths = written_paths(self.doc(document)?, hash);
                        written.push((document.clone(), *hash, paths.into_iter().collect()));
                    }
                }
                let by = action.approver.unwrap_or(action.actor);
                later.push(Later { at, by, written });
            }
        }
        Ok(Since { chosen, later })
    }

    pub(crate) fn written_over(&mut self, since: &Since) -> Result<HashMap<ActionId, Over>, Error> {
        type Writes<'a> = HashMap<Path, Vec<(&'a Later, &'a ChangeHash, &'a Path)>>;
        let mut newest: HashMap<&Document, Writes> = HashMap::new();
        for later in &since.later {
            for (document, hash, written) in &later.written {
                let known = newest.entry(document).or_default();
                for path in written {
                    let known = known.entry(place_of(path)).or_default();
                    known.push((later, hash, path));
                }
            }
        }
        let mut found = HashMap::new();
        for (at, action) in &since.chosen {
            let mut over = Over::default();
            for (document, hash) in &action.changes {
                let mut places: HashSet<Path> = HashSet::new();
                for path in &self.compared(document, hash)?.paths {
                    if !path.last().is_some_and(|key| is_aside(key)) {
                        places.insert(place_of(path));
                    }
                }
                let known = newest.get(document);
                let doc = self.doc(document)?;
                for place in places {
                    let later = known.and_then(|known| known.get(&place)).into_iter();
                    let by = later.flatten().filter(|(later, by, path)| {
                        later.at < *at && !is_shown_over(doc, path, hash, by)
                    });
                    let mut lost = false;
                    for (later, ..) in by {
                        lost = true;
                        add_actor(&mut over.by, &later.by);
                    }
                    over.places += 1;
                    over.lost += usize::from(lost && matches!(document, Document::Table(_)));
                }
            }
            found.insert(action.id.clone(), over);
        }
        Ok(found)
    }
}
