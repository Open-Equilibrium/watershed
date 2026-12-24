use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use automerge::{AutoCommit, ChangeHash, ROOT, ReadDoc};
use sha2::{Digest, Sha256};

use crate::app::ENTRY;
use crate::database::{FIELDS, OPTIONS, ROWS};
use crate::model::{self, APP, BLOCK, BLOCKS, NAME, PAGES, SORT, TABLE, TITLE, VIEWS};
use crate::patch::is_mark_key;
use crate::review::Compared;
use crate::review_lines::thread_of;
use crate::review_stand::{Path, Standing, cell_of, of_cell, rewritten_fields, value_in};
use crate::review_uses::{Id, ids_in};
use crate::revision::batch_after;
use crate::revision_changes::{object, written_paths};
use crate::revision_undo::left_standing;
use crate::row_page::id_of;
use crate::store::Store;
use crate::tab::TABS;
use crate::workspace::Workspace;
use crate::{Action, ActionId, Actor, Applied, BlockId, Document, Error, Operation, PageId, RowId};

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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkTaken {
    pub work: Vec<Work>,
    pub mark: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Work {
    pub on: WorkedOn,
    pub name: String,
    pub values: usize,
    pub shaped: bool,
    pub uses: usize,
    pub by: Vec<Actor>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reverted {
    Applied(Applied),
    Asks(WorkTaken),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevertedAll {
    pub applied: Option<Applied>,
    pub stayed: Vec<ActionId>,
}

type Place = (Document, Path);
type Written = Vec<(Document, ChangeHash, Vec<Path>)>;

struct Later {
    at: usize,
    id: ActionId,
    by: Actor,
    written: Written,
}

pub(crate) struct Since {
    pub(crate) chosen: Vec<(usize, Action)>,
    made: HashMap<ActionId, Vec<Made>>,
    later: Vec<Later>,
    taken: Vec<(usize, Document, ChangeHash, Arc<Compared>)>,
}

#[derive(Default)]
pub(crate) struct Over {
    pub(crate) places: usize,
    pub(crate) lost: usize,
    pub(crate) by: Vec<Actor>,
}

struct Made {
    on: WorkedOn,
    place: Place,
    within: Vec<Place>,
}

impl Made {
    fn holds(&self, document: &Document, place: &[String]) -> bool {
        let mut within = self.within.iter();
        let (own, path) = &self.place;
        let of_field = matches!(self.on, WorkedOn::Field | WorkedOn::Option);
        let mut cell = cell_of(place)
            .filter(|_| of_field && own == document)
            .into_iter();
        within.any(|(known, path)| known == document && place.starts_with(path))
            || cell.any(|(_, field)| path[1] == place[1] && path[3] == field)
    }
}

#[derive(Default)]
struct Worked {
    shaped: bool,
    values: HashSet<(String, String)>,
    by: Vec<Actor>,
    from: BTreeSet<ActionId>,
}

pub(crate) struct Counted {
    pub(crate) work: Work,
    from: BTreeSet<ActionId>,
}

fn add(by: &mut Vec<Actor>, actor: &Actor) {
    if !by.contains(actor) {
        by.push(actor.clone());
    }
}

fn shown_first(a: &Work, b: &Work) -> Ordering {
    (&a.name, a.values).cmp(&(&b.name, b.values))
}

fn is_work(path: &[String], on: &[String]) -> bool {
    !path[on.len()..]
        .iter()
        .any(|key| key == SORT || is_mark_key(key))
}

fn place_of(path: &[String]) -> Path {
    cell_of(path).map_or_else(|| path.to_vec(), |(_, field)| of_cell(path, field))
}

pub(crate) fn made(document: &Document, paths: &[Path]) -> Vec<(WorkedOn, Path)> {
    let mut made: Vec<(WorkedOn, Path)> = Vec::new();
    for path in paths {
        let keys: Vec<&str> = path.iter().map(String::as_str).collect();
        let on = match (document, keys.as_slice()) {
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
    fn made_by(&mut self, action: &Action) -> Result<Vec<Made>, Error> {
        let mut found: Vec<Made> = Vec::new();
        for (document, hash) in &action.changes {
            let change = self.compared(document, hash)?;
            for (on, path) in made(document, &change.paths) {
                let mut within = vec![(document.clone(), path.clone())];
                let mut pages: Vec<PageId> = page_of(on, &path).into_iter().collect();
                if on == WorkedOn::Table {
                    let rows = self.written_row_pages(&BlockId::stored(&path[1]));
                    pages.extend(rows.unwrap_or_default());
                }
                let pages = pages.into_iter();
                within.extend(pages.map(|page| (Document::Page(page), Path::new())));
                let place = (document.clone(), path);
                found.push(Made { on, place, within });
            }
            if let Document::Table(_) = document {
                let fields = rewritten_fields(&change.paths).into_iter();
                found.extend(fields.map(|field| {
                    let options = [field, &[OPTIONS.to_owned()]].concat();
                    Made {
                        on: WorkedOn::Kind,
                        place: (document.clone(), field.to_vec()),
                        within: vec![(document.clone(), options)],
                    }
                }));
            }
            if let Document::App(_) = document {
                let entry = self.doc(document)?.get_at(ROOT, ENTRY, &change.before)?;
                if entry.is_none() {
                    let place = (document.clone(), Path::new());
                    found.push(Made {
                        on: WorkedOn::App,
                        within: vec![place.clone()],
                        place,
                    });
                }
            }
        }
        let (views, mut found): (Vec<Made>, Vec<Made>) = found
            .into_iter()
            .partition(|made| made.on == WorkedOn::View);
        for view in views {
            let (document, path) = &view.place;
            let shown = shown_by(self.doc(document)?, document, path);
            match found
                .iter_mut()
                .find(|made| Some(&made.place) == shown.as_ref())
            {
                Some(made) => made.within.push(view.place),
                None => found.push(view),
            }
        }
        Ok(found)
    }

    pub(crate) fn since(&mut self, ids: &[ActionId]) -> Result<Since, Error> {
        let mut made = HashMap::new();
        let mut documents: Vec<Document> = Vec::new();
        for action in self.actions(ids)? {
            let found = self.made_by(&action)?;
            let within = found.iter().flat_map(|made| &made.within);
            documents.extend(within.map(|(document, _)| document.clone()));
            documents.extend(action.changes.iter().map(|(document, _)| document.clone()));
            made.insert(action.id, found);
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
        let standing: HashSet<ActionId> = left_standing(all.iter().rev())
            .into_iter()
            .cloned()
            .collect();
        let ids: HashSet<&ActionId> = ids.iter().collect();
        let oldest = all.iter().rposition(|action| ids.contains(&action.id));
        all.truncate(oldest.map_or(0, |at| at + 1));
        let documents: HashSet<Document> = documents.into_iter().collect();
        let (mut chosen, mut later) = (Vec::new(), Vec::new());
        let mut taken = Vec::new();
        for (at, action) in all.into_iter().enumerate() {
            let is_chosen = ids.contains(&action.id);
            if is_chosen || pending.contains(&action.id) {
                let known = action.changes.iter();
                for (document, hash) in known.filter(|(known, _)| documents.contains(known)) {
                    let change = self.compared(document, hash)?;
                    taken.push((at, document.clone(), *hash, change));
                }
                if is_chosen {
                    chosen.push((at, action));
                }
            } else if standing.contains(&action.id)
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
                let id = action.id;
                later.push(Later {
                    at,
                    id,
                    by,
                    written,
                });
            }
        }
        Ok(Since {
            chosen,
            made,
            later,
            taken,
        })
    }

    pub(crate) fn work_since(
        &mut self,
        since: &Since,
    ) -> Result<HashMap<ActionId, Vec<Counted>>, Error> {
        let mut all: Vec<(usize, &ActionId, &Made, Worked)> = Vec::new();
        let mut places: HashMap<&Document, HashMap<&[String], Vec<usize>>> = HashMap::new();
        let mut fields: HashSet<Path> = HashSet::new();
        let mut kinds: HashMap<Path, Vec<usize>> = HashMap::new();
        for (at, action) in &since.chosen {
            for made in since.made.get(&action.id).into_iter().flatten() {
                for (document, path) in &made.within {
                    let known = places.entry(document).or_default();
                    known.entry(path.as_slice()).or_default().push(all.len());
                }
                if matches!(made.on, WorkedOn::Field | WorkedOn::Option) {
                    fields.insert(made.place.1[..4].to_vec());
                }
                if made.on == WorkedOn::Kind {
                    let known = kinds.entry(made.place.1.clone()).or_default();
                    known.push(all.len());
                }
                all.push((*at, &action.id, made, Worked::default()));
            }
        }
        let mut standing: HashMap<&Document, Standing> = HashMap::new();
        for (at, document, hash, change) in &since.taken {
            let known = standing.entry(document).or_default();
            known.add(*at, hash, &change.paths);
        }
        for later in &since.later {
            for (document, hash, written) in &later.written {
                let known = standing.entry(document).or_default();
                known.add(later.at, hash, written);
            }
        }
        let by_agent = |later: &&Later| matches!(thread_of(&later.by), Actor::Agent { .. });
        for later in since.later.iter().rev().filter(|later| !by_agent(later)) {
            for (document, hash, written) in &later.written {
                let none = HashMap::new();
                let places = places.get(document).unwrap_or(&none);
                let standing = &standing[document];
                let doc = self.doc(document)?;
                let rewritten = rewritten_fields(written);
                for path in written {
                    let within = (0..=path.len()).filter(|end| is_work(path, &path[..*end]));
                    let within = within.filter_map(|end| places.get(&path[..end]));
                    let mut on: Vec<usize> = within.flatten().copied().collect();
                    let cell = cell_of(path).filter(|_| matches!(document, Document::Table(_)));
                    if let Some((_, field)) = cell {
                        let field: Path =
                            [BLOCKS, &path[1], FIELDS, field].map(str::to_owned).into();
                        let known = fields.contains(&field) || kinds.contains_key(&field);
                        if on.is_empty() && !known || rewritten.contains(field.as_slice()) {
                            continue;
                        }
                        let Some(options) = standing.cell(doc, path, hash) else {
                            continue;
                        };
                        on.extend(places.get(field.as_slice()).into_iter().flatten());
                        on.extend(kinds.get(&field).into_iter().flatten());
                        for option in options {
                            let option = [&field[..], &[OPTIONS.to_owned(), option]].concat();
                            on.extend(places.get(option.as_slice()).into_iter().flatten());
                        }
                    } else if on.is_empty() || !standing.other(doc, path, hash) {
                        continue;
                    }
                    for made in on {
                        let (at, _, _, worked) = &mut all[made];
                        if later.at < *at {
                            add(&mut worked.by, &later.by);
                            worked.from.insert(later.id.clone());
                            match cell {
                                Some((row, field)) => {
                                    worked.values.insert((row.to_owned(), field.to_owned()));
                                }
                                None => worked.shaped = true,
                            }
                        }
                    }
                }
            }
        }
        if let Some((_, oldest)) = since.chosen.last() {
            self.read_mentions(&oldest.id)?;
        }
        let mut found: HashMap<ActionId, Vec<Counted>> = HashMap::new();
        for (_, action, made, mut worked) in all {
            let mut uses: HashSet<(Document, Path)> = HashSet::new();
            let ids = self.ids_of(made)?;
            for found in self.uses_of(&ids)? {
                if !made.holds(&found.document, &found.place) {
                    add(&mut worked.by, &found.mention.by);
                    worked.from.insert(found.mention.id.clone());
                    uses.insert((found.document, found.place));
                }
            }
            if worked.by.is_empty() {
                continue;
            }
            let (document, path) = &made.place;
            if let Some(name) = self.name_of(document, made.on, path)? {
                let work = Work {
                    on: made.on,
                    name,
                    values: worked.values.len(),
                    shaped: worked.shaped,
                    uses: uses.len(),
                    by: worked.by,
                };
                let from = worked.from;
                let counted = Counted { work, from };
                found.entry(action.clone()).or_default().push(counted);
            }
        }
        for work in found.values_mut() {
            work.sort_by(|a, b| shown_first(&a.work, &b.work));
        }
        Ok(found)
    }

    fn ids_of(&mut self, made: &Made) -> Result<HashSet<Id>, Error> {
        let (document, path) = &made.place;
        let mut ids: HashSet<Id> = HashSet::new();
        match (made.on, document) {
            (WorkedOn::Kind, _) => return Ok(ids),
            (_, Document::App(app)) => ids.extend(ids_in(app.as_str())),
            _ => ids.extend(path.last().into_iter().flat_map(|id| ids_in(id))),
        }
        for (document, _) in &made.within {
            if let Document::Page(page) = document {
                ids.extend(ids_in(page.as_str()));
            }
        }
        if made.on == WorkedOn::Table {
            let table = BlockId::stored(&path[1]);
            let doc = self.doc(document)?;
            for part in [FIELDS, ROWS] {
                let entries = object(doc, &[BLOCKS, &path[1], part]);
                let entries = entries.map(|entries| doc.keys(&entries).collect::<Vec<_>>());
                for id in entries.into_iter().flatten() {
                    ids.extend(ids_in(&id));
                    if part == ROWS {
                        ids.extend(ids_in(id_of(&table, &RowId::stored(&id)).as_str()));
                    }
                }
            }
        }
        Ok(ids)
    }

    fn app_title(&mut self, app: &BlockId) -> Result<Option<String>, Error> {
        for (view, page) in self.app_views(app)? {
            let shown = match self.views(&page, 0, usize::MAX) {
                Err(Error::NotFound) => continue,
                shown => shown?,
            };
            if let Some(shown) = shown.into_iter().find(|shown| shown.id == view) {
                return Ok(Some(shown.title));
            }
        }
        Ok(None)
    }

    pub(crate) fn name_of(
        &mut self,
        document: &Document,
        on: WorkedOn,
        path: &[String],
    ) -> Result<Option<String>, Error> {
        if let Document::App(app) = document {
            return self.app_title(app);
        }
        let keys: Vec<&str> = path.iter().map(String::as_str).collect();
        let doc = self.doc(document)?;
        let Some(entry) = object(doc, &keys) else {
            return Ok(None);
        };
        let name = match on {
            WorkedOn::View => {
                let title = model::string(doc, &entry, TITLE).filter(|title| !title.is_empty());
                let table = model::string(doc, &entry, TABLE).map(|table| BlockId::stored(&table));
                title.or_else(|| self.any_table_name(&table?))
            }
            WorkedOn::Page => model::string(doc, &entry, TITLE),
            WorkedOn::Field | WorkedOn::Kind | WorkedOn::Option | WorkedOn::Tab => {
                model::string(doc, &entry, NAME)
            }
            WorkedOn::Table => self.any_table_name(&BlockId::stored(&path[1])),
            WorkedOn::Row => {
                let (table, row) = (BlockId::stored(&path[1]), RowId::stored(&path[3]));
                Some(self.row_title(&table, &row)?)
            }
            WorkedOn::Block | WorkedOn::App => None,
        };
        Ok(Some(name.unwrap_or_default()))
    }

    pub(crate) fn written_over(&mut self, since: &Since) -> Result<HashMap<ActionId, Over>, Error> {
        let mut newest: HashMap<&Document, HashMap<Path, Vec<&Later>>> = HashMap::new();
        for later in &since.later {
            for (document, _, written) in &later.written {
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

    pub fn work_reverted_with(&mut self, ids: &[ActionId]) -> Result<Option<WorkTaken>, Error> {
        let chosen = self.actions(ids)?.into_iter();
        let by_agents =
            chosen.filter(|action| matches!(thread_of(&action.actor), Actor::Agent { .. }));
        let by_agents: Vec<ActionId> = by_agents.map(|action| action.id).collect();
        if by_agents.is_empty() {
            return Ok(None);
        }
        let since = self.since(&by_agents)?;
        let found = self.work_since(&since)?.into_values().flatten();
        let mut found: Vec<Counted> = found.collect();
        found.sort_by(|a, b| shown_first(&a.work, &b.work).then_with(|| a.from.cmp(&b.from)));
        let mut hasher = Sha256::new();
        for Counted { work, from } in &found {
            hasher.update(format!("{work:?} {from:?}"));
        }
        let mark = hasher.finalize();
        Ok((!found.is_empty()).then(|| WorkTaken {
            work: found.into_iter().map(|counted| counted.work).collect(),
            mark: mark.iter().map(|byte| format!("{byte:02x}")).collect(),
        }))
    }

    pub fn revert_told(
        &mut self,
        actor: &Actor,
        ids: &[ActionId],
        told: Option<&str>,
    ) -> Result<Reverted, Error> {
        self.permit(actor)?;
        match self.work_reverted_with(ids)? {
            Some(taken) if told != Some(taken.mark.as_str()) => Ok(Reverted::Asks(taken)),
            _ => self.revert(actor, ids).map(Reverted::Applied),
        }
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
            false => match self.revert(actor, &fits) {
                Err(Error::NoChange) => None,
                applied => Some(applied?),
            },
        };
        Ok(RevertedAll { applied, stayed })
    }
}
