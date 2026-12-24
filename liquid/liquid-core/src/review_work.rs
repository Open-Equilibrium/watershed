use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};

use automerge::{AutoCommit, ChangeHash, ObjId, ObjType, ROOT, ReadDoc, ScalarValue, Value};
use sha2::{Digest, Sha256};

use crate::app::ENTRY;
use crate::database::{CELLS, FIELDS, OPTIONS, ROWS, SEVERAL};
use crate::model::{
    self, APP, BLOCK, BLOCKS, DELETED, KIND, NAME, PAGES, SORT, TABLE, TITLE, VIEWS,
};
use crate::patch::is_mark_key;
use crate::review_lines::thread_of;
use crate::revision::batch_after;
use crate::revision_changes::{object, written_paths};
use crate::revision_undo::left_standing;
use crate::row_page::id_of;
use crate::store::Store;
use crate::tab::TABS;
use crate::values::{self, field_of};
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Actor, Applied, BlockId, Cell, Document, Error, Field, Operation, PageId,
    RowId,
};

pub(crate) type Path = Vec<String>;

const CELL: usize = 5;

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
    pub by: Vec<Actor>,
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
    names: Names,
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

#[derive(Default)]
struct Worked {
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

fn held(doc: &AutoCommit, path: &[String]) -> Option<(Field, Cell)> {
    let (table, row) = (BlockId::stored(&path[1]), RowId::stored(&path[3]));
    object(doc, &[BLOCKS, &path[1], ROWS, &path[3]])?;
    let (_, field) = cell_of(path)?;
    let cells = crate::database::row_cells(doc, &table, &row)?;
    let mut cells = cells.into_iter();
    let found = cells.find(|(known, _)| known.id.as_str() == field)?;
    (found.1 != Cell::Empty).then_some(found)
}

fn value_in<'a>(
    path: &[String],
    read: impl Fn(&ObjId, &str) -> Option<(Value<'a>, ObjId)>,
) -> Option<(Value<'a>, ObjId)> {
    let mut found = (Value::Object(ObjType::Map), ROOT);
    for key in path {
        match found.0 {
            Value::Object(ObjType::Map | ObjType::Table) => {}
            _ => break,
        }
        found = read(&found.1, key)?;
    }
    Some(found)
}

fn option_name(doc: &AutoCommit, path: &[String], hash: &ChangeHash, id: &str) -> Option<String> {
    let field = cell_of(path)?.1;
    let name = [BLOCKS, &path[1], FIELDS, field, OPTIONS, id, NAME].map(str::to_owned);
    let (name, _) = value_in(&name, |of, key| doc.get_at(of, key, [*hash]).ok()?)?;
    name.as_str().map(str::to_owned)
}

type Names = HashMap<Path, HashMap<String, BTreeSet<String>>>;

fn keep_names(doc: &mut AutoCommit, paths: &[Path], hash: &ChangeHash, names: &mut Names) {
    for path in paths {
        let [blocks, _, fields, _, options, id, rest @ ..] = path.as_slice() else {
            continue;
        };
        let names_option = blocks == BLOCKS && fields == FIELDS && options == OPTIONS;
        if !names_option || !(rest.is_empty() || rest == [NAME]) {
            continue;
        }
        let before = doc.get_change_meta_by_hash(hash);
        let before = before
            .map(|change| change.deps.to_vec())
            .unwrap_or_default();
        let key = [&path[..6], &[NAME.to_owned()]].concat();
        for heads in [before, vec![*hash]] {
            let name = value_in(&key, |of, key| doc.get_at(of, key, &heads).ok()?);
            if let Some(name) = name.as_ref().and_then(|(name, _)| name.as_str()) {
                let known = names.entry(path[..4].to_vec()).or_default();
                known.entry(id.clone()).or_default().insert(name.to_owned());
            }
        }
    }
}

fn same_text(wrote: &str, now: &str) -> bool {
    let number = |text: &str| text.trim().parse::<f64>().ok();
    let same = |a: &str| a == now || number(a).is_some_and(|a| number(now) == Some(a));
    same(wrote) || values::split_names(now).iter().any(|name| name == wrote)
}

fn cell_stands(
    doc: &AutoCommit,
    path: &[String],
    hash: &ChangeHash,
    names: Option<&HashMap<String, BTreeSet<String>>>,
) -> Option<Vec<String>> {
    let (field, now) = held(doc, path)?;
    let key = path.get(..CELL + 1)?;
    let (wrote, _) = value_in(key, |of, key| doc.get_at(of, key, [*hash]).ok()?)?;
    let ids = values::ids(&now);
    let option = key[CELL].split_once('/').map(|(_, id)| id.to_owned());
    let name = match (
        option.or_else(|| wrote.as_str().map(str::to_owned)),
        &wrote,
        &now,
    ) {
        (Some(option), ..) if ids.contains(&option.as_str()) => return Some(vec![option]),
        (Some(option), ..) => option_name(doc, path, hash, &option).unwrap_or(option),
        (None, Value::Object(_), _) | (None, _, Cell::Checkbox(_)) => return Some(Vec::new()),
        (None, Value::Scalar(wrote), _) => match wrote.as_ref() {
            ScalarValue::Boolean(_) => return Some(Vec::new()),
            wrote => wrote.as_f64()?.to_string(),
        },
    };
    let text = now.text(&field);
    let renamed = names.into_iter().flat_map(HashMap::values);
    let same =
        |name: &str, now: &String| same_text(name, now) || values::split_names(name).contains(now);
    let mut called = renamed.filter(|known| known.iter().any(|known| same(&name, known)));
    let kept = same(&name, &text) || called.any(|known| known.iter().any(|name| same(name, &text)));
    kept.then(Vec::new)
}

fn stands(doc: &AutoCommit, path: &[String], hash: &ChangeHash) -> bool {
    if path.last().is_some_and(|key| key == DELETED) {
        return false;
    }
    let gone = |end: usize| {
        let deleted = [&path[..end], &[DELETED.to_owned()]].concat();
        let deleted = value_in(&deleted, |of, key| doc.get(of, key).ok()?);
        deleted.is_some_and(|(deleted, _)| deleted.as_bool() == Some(true))
    };
    if (1..=path.len()).any(gone) {
        return false;
    }
    let wrote = value_in(path, |of, key| doc.get_at(of, key, [*hash]).ok()?);
    let now = value_in(path, |of, key| doc.get(of, key).ok()?);
    match (wrote, now) {
        (Some((Value::Object(wrote), _)), Some((Value::Object(now), _))) => wrote == now,
        (Some((Value::Scalar(wrote), _)), Some((Value::Scalar(now), _))) => wrote == now,
        _ => false,
    }
}

fn rewritten_fields(paths: &[Path]) -> HashSet<&[String]> {
    let whole: HashSet<&[String]> = paths.iter().map(Vec::as_slice).collect();
    let fields = paths.iter().filter_map(|path| match path.as_slice() {
        [blocks, _, fields, _, key]
            if blocks == BLOCKS && fields == FIELDS && (key == KIND || key == SEVERAL) =>
        {
            Some(&path[..4])
        }
        _ => None,
    });
    fields.filter(|field| !whole.contains(field)).collect()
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
            let shown = self.shown_by(&view.place)?;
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

    fn shown_by(&mut self, (document, path): &Place) -> Result<Option<Place>, Error> {
        let doc = self.doc(document)?;
        let view = value_in(path, |of, key| doc.get(of, key).ok()?);
        let held = |key| model::string(doc, &view.as_ref()?.1, key);
        let block = |id: String| vec![BLOCKS.to_owned(), id];
        let shown = held(BLOCK).map(|id| (document.clone(), block(id)));
        let table = held(TABLE).map(|id| (Document::Table(BlockId::stored(&id)), block(id)));
        let app = held(APP).map(|id| (Document::App(BlockId::stored(&id)), Path::new()));
        Ok(shown.or(table).or(app))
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
        let mut names = Names::new();
        for (at, action) in all.into_iter().enumerate() {
            let tables = action.changes.iter();
            let tables = tables.filter(|(document, _)| matches!(document, Document::Table(_)));
            for (document, hash) in tables.filter(|(document, _)| documents.contains(document)) {
                let change = self.compared(document, hash)?;
                keep_names(self.doc(document)?, &change.paths, hash, &mut names);
            }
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
            names,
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
        let by_agent = |later: &&Later| matches!(thread_of(&later.by), Actor::Agent { .. });
        for later in since.later.iter().rev().filter(|later| !by_agent(later)) {
            for (document, hash, written) in &later.written {
                let none = HashMap::new();
                let places = places.get(document).unwrap_or(&none);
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
                        let Some(options) = cell_stands(doc, path, hash, since.names.get(&field))
                        else {
                            continue;
                        };
                        on.extend(places.get(field.as_slice()).into_iter().flatten());
                        on.extend(kinds.get(&field).into_iter().flatten());
                        for option in options {
                            let option = [&field[..], &[OPTIONS.to_owned(), option]].concat();
                            on.extend(places.get(option.as_slice()).into_iter().flatten());
                        }
                    } else if on.is_empty() || !stands(doc, path, hash) {
                        continue;
                    }
                    for made in on {
                        let (at, _, _, worked) = &mut all[made];
                        if later.at < *at {
                            add(&mut worked.by, &later.by);
                            worked.from.insert(later.id.clone());
                            let cell = cell.map(|(row, field)| (row.to_owned(), field.to_owned()));
                            worked.values.extend(cell);
                        }
                    }
                }
            }
        }
        let mut found: HashMap<ActionId, Vec<Counted>> = HashMap::new();
        for (_, action, made, worked) in all {
            if worked.by.is_empty() {
                continue;
            }
            let (document, path) = &made.place;
            if let Some(name) = self.name_of(document, made.on, path)? {
                let work = Work {
                    on: made.on,
                    name,
                    values: worked.values.len(),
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
    ) -> Result<Applied, Error> {
        self.permit(actor)?;
        if let Some(taken) = self.work_reverted_with(ids)?
            && told != Some(taken.mark.as_str())
        {
            return Err(Error::Loses);
        }
        self.revert(actor, ids)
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
