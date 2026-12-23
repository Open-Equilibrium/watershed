use std::collections::{HashMap, HashSet};

use automerge::AutoCommit;

use crate::database::{CELLS, FIELDS, OPTIONS, ROWS};
use crate::model::{self, BLOCKS, NAME, PAGES, SORT, TITLE};
use crate::patch::is_mark_key;
use crate::revision::batch_after;
use crate::revision_changes::{object, written_paths};
use crate::revision_undo::left_standing;
use crate::row_page::id_of;
use crate::store::Store;
use crate::values::{self, field_of};
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Actor, Applied, BlockId, Cell, Document, Error, Operation, PageId, RowId,
};

pub(crate) type Path = Vec<String>;

const CELL: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkedOn {
    Field,
    Option,
    Row,
    Table,
    Block,
    Page,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Work {
    pub on: WorkedOn,
    pub name: String,
    pub values: usize,
    pub by: Vec<Actor>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevertedAll {
    pub applied: Option<Applied>,
    pub stayed: Vec<ActionId>,
}

type Written = Vec<(Document, Vec<Path>)>;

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

struct Made {
    at: usize,
    action: ActionId,
    on: WorkedOn,
    values: HashSet<(String, String)>,
    by: Vec<Actor>,
}

#[derive(Default)]
struct MadeIn {
    whole: Option<(Document, Path)>,
    paths: HashSet<Path>,
    options: HashSet<Path>,
}

fn add(by: &mut Vec<Actor>, actor: &Actor) {
    if !by.contains(actor) {
        by.push(actor.clone());
    }
}

fn is_work(path: &[String], on: &[String]) -> bool {
    !path[on.len()..]
        .iter()
        .any(|key| key == SORT || is_mark_key(key))
}

fn place_of(path: &[String]) -> Path {
    let mut place = path.to_vec();
    if let Some((_, field)) = cell_of(path) {
        let field = field.to_owned();
        place.truncate(CELL);
        place.push(field);
    }
    place
}

pub(crate) fn made(document: &Document, paths: &[Path]) -> Vec<(WorkedOn, Path)> {
    let mut made: Vec<(WorkedOn, Path)> = Vec::new();
    for path in paths {
        let keys: Vec<&str> = path.iter().map(String::as_str).collect();
        let on = match (document, keys.as_slice()) {
            (Document::Area(_), [PAGES, _]) => WorkedOn::Page,
            (Document::Page(_), [BLOCKS, _]) => WorkedOn::Block,
            (Document::Table(_), [BLOCKS, _]) => WorkedOn::Table,
            (Document::Table(_), [BLOCKS, _, ROWS, _]) => WorkedOn::Row,
            (Document::Table(_), [BLOCKS, _, FIELDS, _]) => WorkedOn::Field,
            (Document::Table(_), [BLOCKS, _, FIELDS, _, OPTIONS, _]) => WorkedOn::Option,
            _ => continue,
        };
        made.push((on, path.clone()));
    }
    let every = made.clone();
    made.retain(|(_, path)| {
        !every
            .iter()
            .any(|(_, other)| other.len() < path.len() && path.starts_with(other))
    });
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

pub(crate) fn row_of(path: &[String]) -> Option<&[String]> {
    match path {
        [_, _, rows, _, ..] if rows == ROWS => Some(&path[..4]),
        _ => None,
    }
}

pub(crate) fn cell_of(path: &[String]) -> Option<(&str, &str)> {
    match path {
        [_, _, rows, row, cells, key, ..] if rows == ROWS && cells == CELLS => {
            Some((row, field_of(key)))
        }
        _ => None,
    }
}

fn held(doc: &AutoCommit, path: &[String]) -> Option<Cell> {
    let (table, row) = (BlockId::stored(&path[1]), RowId::stored(&path[3]));
    object(doc, &[BLOCKS, &path[1], ROWS, &path[3]])?;
    let (_, field) = cell_of(path)?;
    let cells = crate::database::row_cells(doc, &table, &row)?;
    let mut cells = cells.into_iter();
    let cell = cells.find(|(known, _)| known.id.as_str() == field)?.1;
    (cell != Cell::Empty).then_some(cell)
}

impl MadeIn {
    fn worked_on(&self, doc: &AutoCommit, path: &[String]) -> Vec<Path> {
        let within = (1..=path.len()).map(|end| &path[..end]);
        let within = within.filter(|start| self.paths.contains(*start) && is_work(path, start));
        let mut found: Vec<Path> = within.map(<[String]>::to_vec).collect();
        let Some((_, field)) = cell_of(path) else {
            return found;
        };
        let field: Path = [BLOCKS, &path[1], FIELDS, field].map(str::to_owned).into();
        let (added, options) = (self.paths.contains(&field), self.options.contains(&field));
        if let Some(cell) = (added || options).then(|| held(doc, path)).flatten() {
            let options = values::ids(&cell).into_iter().map(|option| {
                let mut path = field.clone();
                path.extend([OPTIONS.to_owned(), option.to_owned()]);
                path
            });
            found.extend(options.filter(|option| self.paths.contains(option)));
            found.extend(added.then_some(field));
        }
        found
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn since(&mut self, ids: &[ActionId]) -> Result<Since, Error> {
        let recent = self.actions(ids)?;
        let mut documents: Vec<Document> = Vec::new();
        for action in &recent {
            for (document, hash) in &action.changes {
                let change = self.compared(document, hash)?;
                let made = made(document, &change.paths).into_iter();
                let pages = made.filter_map(|(on, path)| page_of(on, &path));
                let pages = pages.map(Document::Page);
                for document in pages.chain([document.clone()]) {
                    if !documents.contains(&document) {
                        documents.push(document);
                    }
                }
            }
        }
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
        let standing: HashSet<ActionId> = left_standing(all.iter().rev())
            .into_iter()
            .cloned()
            .collect();
        let ids: HashSet<&ActionId> = ids.iter().collect();
        let oldest = all.iter().rposition(|action| ids.contains(&action.id));
        all.truncate(oldest.map_or(0, |at| at + 1));
        let (mut chosen, mut later) = (Vec::new(), Vec::new());
        for (at, action) in all.into_iter().enumerate() {
            if ids.contains(&action.id) {
                chosen.push((at, action));
            } else if standing.contains(&action.id)
                && !pending.contains(&action.id)
                && !matches!(action.operation, Operation::Revert { .. })
            {
                let mut written = Written::new();
                for (document, hash) in &action.changes {
                    if documents.contains(document) {
                        let paths = written_paths(self.doc(document)?, hash);
                        written.push((document.clone(), paths.into_iter().collect()));
                    }
                }
                let by = action.approver.unwrap_or(action.actor);
                later.push(Later { at, by, written });
            }
        }
        Ok(Since { chosen, later })
    }

    pub(crate) fn work_since(
        &mut self,
        since: &Since,
    ) -> Result<HashMap<ActionId, Vec<Work>>, Error> {
        let mut places: HashMap<Document, MadeIn> = HashMap::new();
        let mut all: HashMap<(Document, Path), Made> = HashMap::new();
        for (at, action) in &since.chosen {
            for (document, hash) in &action.changes {
                let change = self.compared(document, hash)?;
                for (on, path) in made(document, &change.paths) {
                    let known = places.entry(document.clone()).or_default();
                    known.paths.insert(path.clone());
                    if on == WorkedOn::Option {
                        known.options.insert(path[..4].to_vec());
                    }
                    let key = (document.clone(), path);
                    if let Some(page) = page_of(on, &key.1) {
                        places.entry(Document::Page(page)).or_default().whole = Some(key.clone());
                    }
                    let made = Made {
                        at: *at,
                        action: action.id.clone(),
                        on,
                        values: HashSet::new(),
                        by: Vec::new(),
                    };
                    all.insert(key, made);
                }
            }
        }
        for later in since.later.iter().rev() {
            for (document, written) in &later.written {
                let Some(places) = places.get(document) else {
                    continue;
                };
                let doc = self.doc(document)?;
                for path in written {
                    let worked = places.worked_on(doc, path).into_iter();
                    let worked = worked.map(|on| (document.clone(), on));
                    for key in worked.chain(places.whole.clone()) {
                        if let Some(made) = all.get_mut(&key).filter(|made| later.at < made.at) {
                            add(&mut made.by, &later.by);
                            let cell = cell_of(path).filter(|_| key.0 == *document);
                            let cell = cell.map(|(row, field)| (row.to_owned(), field.to_owned()));
                            made.values.extend(cell);
                        }
                    }
                }
            }
        }
        let mut found: HashMap<ActionId, Vec<Work>> = HashMap::new();
        for ((document, path), made) in all {
            if made.by.is_empty() {
                continue;
            }
            if let Some(name) = self.name_of(&document, made.on, &path)? {
                let work = Work {
                    on: made.on,
                    name,
                    values: made.values.len(),
                    by: made.by,
                };
                found.entry(made.action).or_default().push(work);
            }
        }
        for work in found.values_mut() {
            work.sort_by(|a, b| (&a.name, a.values).cmp(&(&b.name, b.values)));
        }
        Ok(found)
    }

    pub(crate) fn name_of(
        &mut self,
        document: &Document,
        on: WorkedOn,
        path: &[String],
    ) -> Result<Option<String>, Error> {
        let keys: Vec<&str> = path.iter().map(String::as_str).collect();
        let doc = self.doc(document)?;
        let Some(entry) = object(doc, &keys) else {
            return Ok(None);
        };
        let name = match on {
            WorkedOn::Page => model::string(doc, &entry, TITLE),
            WorkedOn::Field | WorkedOn::Option => model::string(doc, &entry, NAME),
            WorkedOn::Table => self.any_table_name(&BlockId::stored(&path[1])),
            WorkedOn::Row => {
                let (table, row) = (BlockId::stored(&path[1]), RowId::stored(&path[3]));
                Some(self.row_title(&table, &row)?)
            }
            WorkedOn::Block => None,
        };
        Ok(Some(name.unwrap_or_default()))
    }

    pub(crate) fn written_over(&mut self, since: &Since) -> Result<HashMap<ActionId, Over>, Error> {
        let mut newest: HashMap<&Document, HashMap<Path, Vec<&Later>>> = HashMap::new();
        for later in &since.later {
            for (document, written) in &later.written {
                let known = newest.entry(document).or_default();
                for path in written {
                    known.entry(place_of(path)).or_default().push(later);
                }
            }
        }
        let mut found = HashMap::new();
        for (at, action) in &since.chosen {
            let mut over = Over::default();
            for (document, hash) in &action.changes {
                let mut places: HashSet<Path> = HashSet::new();
                for path in &self.compared(document, hash)?.paths {
                    if !path.last().is_some_and(|key| is_mark_key(key)) {
                        places.insert(place_of(path));
                    }
                }
                let known = newest.get(document);
                for place in places {
                    let later = known.and_then(|known| known.get(&place)).into_iter();
                    let by = later.flatten().filter(|later| later.at < *at);
                    let mut lost = false;
                    for later in by {
                        lost = true;
                        add(&mut over.by, &later.by);
                    }
                    over.places += 1;
                    over.lost += usize::from(lost && matches!(document, Document::Table(_)));
                }
            }
            found.insert(action.id.clone(), over);
        }
        Ok(found)
    }

    pub fn work_reverted_with(&mut self, ids: &[ActionId]) -> Result<Vec<Work>, Error> {
        let since = self.since(ids)?;
        Ok(self.work_since(&since)?.into_values().flatten().collect())
    }

    pub fn revert_all(&mut self, actor: &Actor, ids: &[ActionId]) -> Result<RevertedAll, Error> {
        self.permit(actor)?;
        let since = self.since(ids)?;
        let work = self.work_since(&since)?;
        let over = self.written_over(&since)?;
        let mut stayed = Vec::new();
        let mut open: Vec<ActionId> = Vec::new();
        for (_, action) in &since.chosen {
            let over = over.get(&action.id);
            let stays = work.contains_key(&action.id)
                || !self.kept(action)
                || over.is_some_and(|over| over.places > 0 && over.lost == over.places);
            let part = if stays { &mut stayed } else { &mut open };
            part.push(action.id.clone());
        }
        let mut fits: Vec<ActionId> = Vec::new();
        let mut parts = vec![open];
        while let Some(mut part) = parts.pop() {
            if part.is_empty() {
                continue;
            }
            let tried: Vec<ActionId> = fits.iter().chain(&part).cloned().collect();
            match self.try_revert(&tried) {
                Ok(()) | Err(Error::NoChange) => fits = tried,
                Err(Error::Conflict) if part.len() > 1 => {
                    let older = part.split_off(part.len() / 2);
                    parts.extend([older, part]);
                }
                Err(Error::Conflict) => stayed.append(&mut part),
                Err(error) => return Err(error),
            }
        }
        let applied = match fits.is_empty() {
            true => None,
            false => Some(self.revert(actor, &fits)?),
        };
        Ok(RevertedAll { applied, stayed })
    }
}
