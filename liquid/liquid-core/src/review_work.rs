use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use automerge::{AutoCommit, ChangeHash, ROOT, ReadDoc};
use sha2::{Digest, Sha256};

use crate::app::ENTRY;
use crate::database::{FIELDS, OPTIONS, ROWS};
use crate::joined::{own_column, own_value};
use crate::model::{
    self, APP, AREAS, BLOCK, BLOCKS, DELETED, ICON, NAME, PAGES, PARENT, SORT, TABLE, TABLES,
    TITLE, VIEWS,
};
use crate::review::Compared;
use crate::review_behind::Sought as TextSought;
use crate::review_inside::{Brought, documents_of};
use crate::review_lines::{add_actor, thread_of};
use crate::review_moves::{blocks_written, texts_written};
use crate::review_stand::{
    Path, Standing, cell_of, is_aside, is_shown_over, of_cell, rewritten_fields, value_in,
};
use crate::review_staying::{OnPages, WrittenOn, is_live};
use crate::review_uses::{Sought, ids_in};
use crate::revision::batch_after;
use crate::revision_changes::written_paths;
use crate::revision_undo::left_standing;
use crate::row_page::id_of;
use crate::run_history::run_of;
use crate::store::Store;
use crate::tab::TABS;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Actor, Applied, BlockId, Document, Error, FieldId, Mutation, Operation,
    OptionId, PageId, RowId,
};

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkTaken {
    pub work: Vec<WorkDone>,
    pub mark: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkDone {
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

pub(crate) type Place = (Document, Path);
type Written = Vec<(Document, ChangeHash, Vec<Path>)>;

struct Later {
    at: usize,
    id: ActionId,
    by: Actor,
    written: Written,
}

struct Taken {
    at: usize,
    id: ActionId,
    document: Document,
    hash: ChangeHash,
    change: Arc<Compared>,
}

pub(crate) struct Since {
    pub(crate) chosen: Vec<(usize, Action)>,
    made: HashMap<ActionId, Vec<Made>>,
    later: Vec<Later>,
    taken: Vec<Taken>,
}

impl Since {
    fn moves(&self, page: &PageId) -> bool {
        let chosen = |taken: &&Taken| self.chosen.iter().any(|(_, action)| action.id == taken.id);
        let paths = self.taken.iter().filter(chosen);
        let mut paths = paths.flat_map(|taken| &taken.change.paths);
        paths.any(|path| matches!(&path[..], [map, id] | [map, id, _] if map == PAGES && id == page.as_str() && path.get(2).is_none_or(|key| key == PARENT)))
    }

    fn written_on_pages(&self) -> WrittenOn {
        let chosen = |taken: &&Taken| self.chosen.iter().any(|(_, action)| action.id == taken.id);
        let mut written = WrittenOn::new();
        for taken in self.taken.iter().filter(chosen) {
            let blocks = blocks_written(&taken.change.paths);
            if matches!(taken.document, Document::Page(_)) && !blocks.is_empty() {
                let known = written.entry(taken.document.clone()).or_default();
                known.extend(
                    blocks
                        .into_iter()
                        .map(|block| (block.to_owned(), taken.hash)),
                );
            }
        }
        written
    }

    fn told_in_text(
        &self,
        put: &ChangeHash,
        people: Vec<(ActionId, Actor)>,
        found: &mut HashMap<ActionId, Vec<Counted>>,
    ) {
        let taken = self.taken.iter().find(|taken| taken.hash == *put);
        if let Some(taken) = taken {
            let known = found.entry(taken.id.clone()).or_default();
            known.push(Counted::of_text(people));
        }
    }

    fn text_sought(
        &self,
        document: &Document,
        is_made: impl Fn(&str) -> bool,
        is_gone: impl Fn(&str) -> bool,
    ) -> TextSought {
        let chosen = self.chosen.iter().map(|(_, action)| &action.id);
        let chosen: HashSet<&ActionId> = chosen.collect();
        let returns = |taken: &&Taken| {
            let mut blocks = blocks_written(&taken.change.paths).into_iter();
            chosen.contains(&taken.id) && !blocks.any(&is_gone)
        };
        let taken = self
            .taken
            .iter()
            .filter(|taken| taken.document == *document);
        let (own, stay): (Vec<&Taken>, Vec<&Taken>) = taken.partition(returns);
        let later = self.later.iter().filter(|later| is_agent(&later.by));
        let later = later.flat_map(|later| &later.written);
        let later = later.filter(|(known, ..)| known == document);
        let other = stay.iter().flat_map(|taken| &taken.change.paths);
        let blocks = texts_written(other.chain(later.flat_map(|(.., paths)| paths)));
        let blocks = blocks
            .into_iter()
            .filter(|block| is_made(block) && !is_gone(block));
        let blocks: BTreeSet<String> = blocks.map(str::to_owned).collect();
        let stay = stay.iter().filter(|taken| chosen.contains(&taken.id));
        let mut put = Vec::new();
        for taken in stay.clone() {
            let written = texts_written(&taken.change.paths).into_iter();
            let written = written.filter(|block| !is_made(block) && !is_gone(block));
            put.extend(written.map(|block| (block.to_owned(), taken.hash)));
        }
        let into: HashSet<&str> = put.iter().map(|(block, _)| block.as_str()).collect();
        let mut cut = Vec::new();
        for taken in own.iter().chain(stay) {
            let written = blocks_written(&taken.change.paths).into_iter();
            let written = written.filter(|block| blocks.contains(*block) || into.contains(block));
            cut.extend(written.map(|block| (block.to_owned(), taken.hash)));
        }
        TextSought {
            blocks,
            cut,
            put,
            returned: own.iter().map(|taken| taken.hash).collect(),
            ..TextSought::default()
        }
    }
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
    brought: Vec<Brought>,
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
    pub(crate) work: WorkDone,
    from: BTreeSet<ActionId>,
}

impl Counted {
    fn of_text(people: Vec<(ActionId, Actor)>) -> Self {
        let mut by = Vec::new();
        people
            .iter()
            .for_each(|(_, person)| add_actor(&mut by, person));
        let work = WorkDone {
            on: WorkedOn::Block,
            name: String::new(),
            values: 0,
            shaped: true,
            uses: 0,
            by,
        };
        let from = people.into_iter().map(|(from, _)| from).collect();
        Self { work, from }
    }
}

pub(crate) fn is_agent(by: &Actor) -> bool {
    matches!(thread_of(by), Actor::Agent { .. })
}

fn shown_first(a: &Counted, b: &Counted) -> Ordering {
    let of = |counted: &Counted| (counted.work.name.clone(), counted.work.values);
    of(a).cmp(&of(b)).then_with(|| a.from.cmp(&b.from))
}

pub(crate) fn is_work(path: &[String], on: &[String]) -> bool {
    !path[on.len()..]
        .iter()
        .any(|key| key == SORT || is_aside(key))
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

fn shown_again(doc: &AutoCommit, hash: &ChangeHash, paths: &[Path]) -> Vec<Path> {
    let entries = paths.iter().filter_map(|path| match &path[..] {
        [map, _, key] if [BLOCKS, VIEWS].contains(&map.as_str()) && key == DELETED => {
            let (held, _) = value_in(doc, path, Some(&[*hash]))?;
            (held.as_bool() == Some(false)).then(|| path[..2].to_vec())
        }
        _ => None,
    });
    entries.collect()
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
            let mut paths = change.paths.clone();
            if matches!(
                action.operation,
                Operation::Mutation(Mutation::StartPagesAgain { .. })
            ) {
                paths.extend(shown_again(self.doc(document)?, hash, &change.paths));
            }
            for (on, path) in made(document, &paths) {
                let mut within = vec![(document.clone(), path.clone())];
                let mut pages: Vec<PageId> = page_of(on, &path).into_iter().collect();
                if on == WorkedOn::Table {
                    let rows = self.written_row_pages(&BlockId::stored(&path[1]));
                    pages.extend(rows.unwrap_or_default());
                    let entry = |key: &str| [TABLES, &path[1], key].map(str::to_owned).into();
                    within.extend([NAME, ICON].map(|key| (Document::Workspace, entry(key))));
                }
                within.extend(pages.iter().flat_map(documents_of));
                let (inside, brought) = self.inside(action, (document, on, &path))?;
                within.extend(inside);
                let place = (document.clone(), path);
                found.push(Made {
                    on,
                    place,
                    within,
                    brought,
                });
            }
            if let Document::Table(_) = document {
                let fields = rewritten_fields(&change.paths).into_iter();
                found.extend(fields.map(|field| {
                    let options = [field, &[OPTIONS.to_owned()]].concat();
                    Made {
                        on: WorkedOn::Kind,
                        place: (document.clone(), field.to_vec()),
                        within: vec![(document.clone(), options)],
                        brought: Vec::new(),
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
                        brought: Vec::new(),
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
        let standing: HashSet<ActionId> = left_standing(&all).into_iter().cloned().collect();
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
                    taken.push(Taken {
                        at,
                        id: action.id.clone(),
                        document: document.clone(),
                        hash: *hash,
                        change,
                    });
                }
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
        together: &[ActionId],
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
                let mut worked = Worked::default();
                for brought in &made.brought {
                    if !brought.under.iter().any(|page| since.moves(page)) {
                        worked.shaped = true;
                        worked.from.insert(brought.from.clone());
                        add_actor(&mut worked.by, &brought.by);
                    }
                }
                all.push((*at, &action.id, made, worked));
            }
        }
        let mut standing: HashMap<&Document, Standing> = HashMap::new();
        for taken in &since.taken {
            let known = standing.entry(&taken.document).or_default();
            known.add(taken.at, &taken.hash, &taken.change.paths);
        }
        let reverted = since.chosen.iter().flat_map(|(_, action)| &action.changes);
        for (document, hash) in reverted {
            standing.entry(document).or_default().revert(hash);
        }
        for later in &since.later {
            for (document, hash, written) in &later.written {
                let known = standing.entry(document).or_default();
                known.add(later.at, hash, written);
            }
        }
        for later in since
            .later
            .iter()
            .rev()
            .filter(|later| !is_agent(&later.by))
        {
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
                            add_actor(&mut worked.by, &later.by);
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
        let mut found: HashMap<ActionId, Vec<Counted>> = HashMap::new();
        let mut theirs = OnPages::new();
        let none = HashMap::new();
        let taken = since.taken.iter().map(|taken| &taken.document);
        let pages = places.keys().copied().chain(taken);
        let pages = pages.filter(|document| matches!(document, Document::Page(_)));
        for document in pages.collect::<HashSet<_>>() {
            let places = places.get(document).unwrap_or(&none);
            let on = |block: &str| -> Vec<usize> {
                let path = [BLOCKS, block].map(str::to_owned);
                let within = (0..=path.len()).filter_map(|end| places.get(&path[..end]));
                within.flatten().copied().collect()
            };
            let Some(known) = standing.get(document) else {
                continue;
            };
            let doc = self.doc(document)?;
            let is_gone = |block: &str| known.is_gone(doc, &[BLOCKS, block].map(str::to_owned));
            let sought = since.text_sought(document, |block| !on(block).is_empty(), is_gone);
            if sought.blocks.is_empty() && sought.put.is_empty() {
                continue;
            }
            let behind = self.people_behind(document, &sought)?;
            theirs.insert(document.clone(), behind.theirs);
            for ((block, put), people) in behind.people {
                if let Some(put) = put {
                    since.told_in_text(&put, people, &mut found);
                    continue;
                }
                for (from, by) in people {
                    for made in on(&block) {
                        let worked = &mut all[made].3;
                        add_actor(&mut worked.by, &by);
                        worked.from.insert(from.clone());
                        worked.shaped = true;
                    }
                }
            }
        }
        let sought = all.iter().map(|(_, _, made, _)| self.sought(made));
        let sought = sought.collect::<Result<Vec<Sought>, Error>>()?;
        let named = all.iter().zip(&sought).rev();
        let mut named = named.filter(|(_, sought)| !sought.is_empty());
        if let Some(((_, oldest, _, _), _)) = named.next() {
            self.read_mentions(oldest)?;
        }
        let grown = all.iter().filter(|(_, _, made, worked)| {
            matches!(made.on, WorkedOn::Block | WorkedOn::View) && worked.shaped
        });
        let grown = grown.map(|(_, action, made, _)| ((*action).clone(), made.place.clone()));
        let written = since.written_on_pages();
        let is_made = |document: &Document, block: &str| {
            let path = [BLOCKS, block].map(str::to_owned);
            let known = places.get(document);
            known.is_some_and(|known| (0..=path.len()).any(|end| known.contains_key(&path[..end])))
        };
        let tried = self.staying(together, grown.collect(), (&theirs, &written), is_made)?;
        for ((_, action, made, mut worked), sought) in all.into_iter().zip(sought) {
            if tried.staying.contains(&made.place) {
                continue;
            }
            let mut uses: HashSet<(Document, Path)> = HashSet::new();
            for found in self.uses_of(&sought)? {
                if !made.holds(&found.document, &found.place) {
                    add_actor(&mut worked.by, &found.writer.by);
                    worked.from.insert(found.writer.id.clone());
                    uses.insert((found.document, found.place));
                }
            }
            if worked.by.is_empty() {
                continue;
            }
            let (document, path) = &made.place;
            let doc = self.doc(document)?;
            if standing
                .get(document)
                .is_some_and(|known| known.is_gone(doc, path))
            {
                continue;
            }
            if let Some(name) = self.name_of(document, made.on, path)? {
                let work = WorkDone {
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
        for (document, lost) in &tried.lost {
            for (put, people) in self.linked_by(document, &written[document], lost)? {
                since.told_in_text(&put, people, &mut found);
            }
        }
        for (document, back) in tried.back {
            let doc = self.doc(&document)?;
            let going = written.get(&document).into_iter().flatten();
            let going =
                going.filter(|(block, _)| is_live(doc, &[BLOCKS, block].map(str::to_owned)));
            let sought = TextSought {
                going: going.cloned().collect(),
                back,
                ..TextSought::default()
            };
            for ((_, put), people) in self.people_behind(&document, &sought)?.people {
                if let Some(put) = put {
                    since.told_in_text(&put, people, &mut found);
                }
            }
        }
        for work in found.values_mut() {
            work.sort_by(shown_first);
        }
        Ok(found)
    }

    fn sought(&mut self, made: &Made) -> Result<Sought, Error> {
        let (document, path) = &made.place;
        let mut sought = Sought::default();
        if made.on == WorkedOn::Kind {
            return Ok(sought);
        }
        for (document, path) in &made.within {
            let id = match (document, path.as_slice()) {
                (Document::Page(page), []) => page.as_str(),
                (Document::App(app), []) => app.as_str(),
                (_, [views, view]) if views == VIEWS => view,
                _ => continue,
            };
            sought.own.extend(ids_in(id));
        }
        let own = path.last().map_or("", String::as_str);
        let Document::Table(table) = document else {
            sought.own.extend(ids_in(own));
            return Ok(sought);
        };
        sought.table = Some(table.clone());
        match made.on {
            WorkedOn::Table => {
                sought.own.extend(ids_in(own));
                let doc = self.doc(document)?;
                for part in [FIELDS, ROWS] {
                    let entries = [BLOCKS, own, part].map(str::to_owned);
                    let entries = value_in(doc, &entries, None).into_iter();
                    let ids = entries.flat_map(|(_, entries)| doc.keys(&entries));
                    for id in ids {
                        let (known, shown) = match part {
                            ROWS => {
                                let page = id_of(table, &RowId::stored(&id));
                                (&mut sought.rows, page.to_string())
                            }
                            _ => {
                                let column = own_column(table, &FieldId::stored(&id));
                                (&mut sought.shape, column.to_string())
                            }
                        };
                        known.extend(ids_in(&id));
                        sought.own.extend(ids_in(&shown));
                    }
                }
            }
            WorkedOn::Row => sought.rows.extend(ids_in(own)),
            on => {
                sought.shape.extend(ids_in(own));
                let column = match on {
                    WorkedOn::Field => own_column(table, &FieldId::stored(own)).to_string(),
                    WorkedOn::Option => own_value(table, &OptionId::stored(own)).to_string(),
                    _ => String::new(),
                };
                sought.own.extend(ids_in(&column));
            }
        }
        Ok(sought)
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
        let doc = self.doc(document)?;
        let Some((_, entry)) = value_in(doc, path, None) else {
            return Ok(None);
        };
        let name = match on {
            WorkedOn::View => {
                let title = model::string(doc, &entry, TITLE).filter(|title| !title.is_empty());
                let table = model::string(doc, &entry, TABLE).map(|table| BlockId::stored(&table));
                title.or_else(|| self.any_table_name(&table?))
            }
            WorkedOn::Page => model::string(doc, &entry, TITLE),
            WorkedOn::Area => model::string(doc, &entry, NAME),
            WorkedOn::Field | WorkedOn::Kind | WorkedOn::Option | WorkedOn::Tab => {
                model::string(doc, &entry, NAME)
            }
            WorkedOn::Table => self.any_table_name(&BlockId::stored(&path[1])),
            WorkedOn::Row => {
                let (table, row) = (BlockId::stored(&path[1]), RowId::stored(&path[3]));
                match self.row_title(&table, &row) {
                    Err(Error::NotFound) => None,
                    title => Some(title?),
                }
            }
            WorkedOn::Block | WorkedOn::App => None,
        };
        Ok(Some(name.unwrap_or_default()))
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

    pub fn work_reverted_with(&mut self, ids: &[ActionId]) -> Result<Option<WorkTaken>, Error> {
        let chosen = self.actions(ids)?.into_iter();
        let by_agents = chosen.filter(|action| is_agent(&action.actor));
        let by_agents: Vec<ActionId> = by_agents.map(|action| action.id).collect();
        if by_agents.is_empty() {
            return Ok(None);
        }
        let since = self.since(&by_agents)?;
        let found = self.work_since(&since, ids)?.into_values().flatten();
        let mut found: Vec<Counted> = found.collect();
        found.sort_by(shown_first);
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
        let mut since = self.since(ids)?;
        let over = self.written_over(&since)?;
        let chosen = since.chosen.iter().map(|(_, action)| action.id.clone());
        let chosen: Vec<ActionId> = chosen.collect();
        let mut kept = HashSet::new();
        for (_, action) in &since.chosen {
            let over = over.get(&action.id);
            if over.is_none_or(|over| over.places == 0 || over.lost < over.places)
                && self.kept(action)?
            {
                kept.insert(action.id.clone());
            }
        }
        since.chosen.retain(|(_, action)| kept.contains(&action.id));
        let fits = loop {
            let count = since.chosen.len();
            let open = since.chosen.iter().map(|(_, action)| action.id.clone());
            let open: Vec<ActionId> = open.collect();
            let work = self.work_since(&since, &open)?;
            since
                .chosen
                .retain(|(_, action)| !work.contains_key(&action.id));
            if since.chosen.len() == count {
                let open = since.chosen.iter().map(|(_, action)| action.id.clone());
                let fits = self.fitting(open.collect())?;
                since.chosen.retain(|(_, action)| fits.contains(&action.id));
                if since.chosen.len() == count {
                    break fits;
                }
            }
        };
        let applied = match fits.is_empty() {
            true => None,
            false => match self.revert(actor, &fits) {
                Err(Error::NoChange) => None,
                applied => Some(applied?),
            },
        };
        let stayed = chosen.into_iter().filter(|id| !fits.contains(id));
        Ok(RevertedAll {
            applied,
            stayed: stayed.collect(),
        })
    }

    fn fitting(&mut self, open: Vec<ActionId>) -> Result<Vec<ActionId>, Error> {
        let mut fits: Vec<ActionId> = Vec::new();
        let mut parts = vec![open];
        while let Some(mut part) = parts.pop() {
            if part.is_empty() {
                continue;
            }
            let tried: Vec<ActionId> = fits.iter().chain(&part).cloned().collect();
            match self.try_revert(&tried, |_, _| Ok(())) {
                Ok(()) | Err(Error::NoChange) => fits = tried,
                Err(Error::Conflict) if part.len() > 1 => {
                    let older = part.split_off(part.len() / 2);
                    parts.extend([older, part]);
                }
                Err(Error::Conflict) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(fits)
    }
}
