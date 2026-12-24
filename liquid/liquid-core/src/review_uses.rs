use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use automerge::legacy::OpType;
use automerge::{AutoCommit, ChangeHash, ObjType, ReadDoc, ScalarValue, Value};

use crate::automation::{ATTENTION, LAST};
use crate::database::{CELLS, FIELDS, LINK, OPTIONS, ROWS};
use crate::inverse::MARK;
use crate::link_index::LINKS;
use crate::model::{self, APPS, BLOCKS, DELETED, SORT, TABLES, VIEWS};
use crate::patch::is_mark_key;
use crate::proposal::PROPOSALS;
use crate::review_lines::thread_of;
use crate::review_stand::{CELL, Found, Heads, Path, cell_of, deletions, of_cell, read, value_in};
use crate::revision::batch_after;
use crate::revision_changes::{object, written_by, written_paths};
use crate::section_value::REGISTRY;
use crate::store::Store;
use crate::values::field_of;
use crate::workspace::Workspace;
use crate::{Action, ActionId, Actor, BlockId, Document, Error, Operation};

pub(crate) type Id = u128;

pub(crate) struct Writer {
    pub(crate) id: ActionId,
    pub(crate) by: Actor,
    order: i64,
    is_agent: bool,
    changes: Vec<(Document, ChangeHash)>,
}

struct Reference {
    writer: Arc<Writer>,
    document: Document,
    path: Path,
}

type Referred = (Arc<Writer>, Arc<Reference>);

pub(crate) struct Use {
    pub(crate) writer: Arc<Writer>,
    pub(crate) document: Document,
    pub(crate) place: Path,
}

#[derive(Default)]
pub(crate) struct Sought {
    pub(crate) own: HashSet<Id>,
    pub(crate) rows: HashSet<Id>,
    pub(crate) shape: HashSet<Id>,
    pub(crate) table: Option<BlockId>,
}

#[derive(Default)]
pub(crate) struct Mentions {
    read: HashSet<ActionId>,
    oldest: Option<ActionId>,
    orders: (i64, i64),
    of: HashMap<Id, Vec<Arc<Reference>>>,
    undone_by: HashMap<ActionId, Vec<ActionId>>,
    places: HashMap<ChangeHash, Arc<HashSet<Path>>>,
}

pub(crate) fn ids_in(text: &str) -> impl Iterator<Item = Id> {
    let words = text.split(|letter: char| !letter.is_ascii_hexdigit());
    let ids = words.filter(|word| word.len() == 32);
    ids.filter_map(|id| Id::from_str_radix(id, 16).ok())
}

fn scalar_ids(value: &ScalarValue) -> impl Iterator<Item = Id> {
    let text = match value {
        ScalarValue::Str(text) => text.as_str(),
        _ => "",
    };
    ids_in(text)
}

fn names_an_entry(map: &[String]) -> bool {
    const HELD: [&str; 7] = [
        FIELDS,
        ROWS,
        OPTIONS,
        CELLS,
        crate::tab::TABS,
        crate::drawing::ELEMENTS,
        crate::calculation::LINES,
    ];
    matches!(map, [_, .., last] if HELD.contains(&last.as_str()))
}

fn key_ids(map: &[String], key: &str) -> impl Iterator<Item = Id> {
    let told = match key.split_once('/') {
        Some((_, told)) => told,
        None if names_an_entry(map) => "",
        None => key,
    };
    ids_in(told)
}

fn is_told(document: &Document, path: &[String]) -> bool {
    let first = path.first().map_or("", String::as_str);
    let last = path.last().map_or("", String::as_str);
    let is_record = match document {
        Document::Workspace => {
            [LINKS, PROPOSALS, REGISTRY, TABLES, APPS].contains(&first)
                || [LAST, ATTENTION].contains(&last)
        }
        Document::Table(_) | Document::App(_) => first == VIEWS,
        Document::Source(_) => first.starts_with(crate::source::USED),
        _ => false,
    };
    let is_place = [SORT, DELETED].contains(&last) || last.starts_with(crate::joined::RANKED);
    !is_record
        && !is_place
        && !is_mark_key(last)
        && !last.starts_with(MARK)
        && !first.starts_with(crate::template_read::ORIGIN)
}

fn gathered(
    doc: &AutoCommit,
    (path, found): (&mut Path, &Found),
    heads: Heads,
    ids: &mut Vec<HashSet<Id>>,
) {
    let (value, id) = found;
    match value {
        Value::Scalar(value) => ids.push(scalar_ids(value).collect()),
        Value::Object(ObjType::Text) => {
            let marks = match heads {
                Some(heads) => doc.marks_at(id, heads),
                None => doc.marks(id),
            };
            let marks = marks.unwrap_or_default();
            ids.extend(marks.iter().map(|mark| scalar_ids(mark.value()).collect()));
        }
        Value::Object(ObjType::List) => {
            let count = heads.map_or_else(|| doc.length(id), |heads| doc.length_at(id, heads));
            for at in 0..count {
                if let Some(item) = read(doc, id, at, heads) {
                    path.push(String::new());
                    gathered(doc, (path, &item), heads, ids);
                    path.pop();
                }
            }
        }
        Value::Object(_) => {
            let keys: Vec<String> = match heads {
                Some(heads) => doc.keys_at(id, heads).collect(),
                None => doc.keys(id).collect(),
            };
            for key in keys {
                if let Some(held) = read(doc, id, key.as_str(), heads) {
                    ids.push(key_ids(path, &key).collect());
                    path.push(key);
                    gathered(doc, (path, &held), heads, ids);
                    path.pop();
                }
            }
        }
    }
}

fn together_at(doc: &AutoCommit, place: &[String], heads: Heads) -> Vec<HashSet<Id>> {
    let mut ids = Vec::new();
    if !deletions(doc, place, heads).is_empty() {
        return ids;
    }
    let mut keys = vec![place.to_vec()];
    if let Some((_, field)) = cell_of(place) {
        let cells = value_in(doc, &place[..CELL], heads);
        keys = cells.map_or_else(Vec::new, |(_, cells)| {
            let keys: Vec<String> = match heads {
                Some(heads) => doc.keys_at(&cells, heads).collect(),
                None => doc.keys(&cells).collect(),
            };
            let of_field = keys.into_iter().filter(|key| field_of(key) == field);
            of_field.map(|key| of_cell_key(place, key)).collect()
        });
    }
    for mut path in keys {
        if let Some(found) = value_in(doc, &path, heads) {
            if let Some((key, map)) = path.split_last() {
                ids.push(key_ids(map, key).collect());
            }
            gathered(doc, (&mut path, &found), heads, &mut ids);
        }
    }
    ids
}

fn ids_at(doc: &AutoCommit, place: &[String], heads: Heads) -> HashSet<Id> {
    let ids = together_at(doc, place, heads).into_iter();
    ids.flatten().collect()
}

fn links_to(doc: &AutoCommit, table: &str, field: &str) -> Option<String> {
    let field = object(doc, &[BLOCKS, table, FIELDS, field])?;
    model::string(doc, &field, LINK)
}

fn of_cell_key(place: &[String], key: String) -> Path {
    [&place[..CELL], &[key]].concat()
}

fn place_of(path: &[String]) -> Path {
    if let Some((_, field)) = cell_of(path) {
        return of_cell(path, field);
    }
    let item = path.iter().position(String::is_empty);
    path[..item.unwrap_or(path.len())].to_vec()
}

pub(crate) fn told_of(document: &Document, path: &[String]) -> Path {
    if matches!(document, Document::Table(_)) && cell_of(path).is_some() {
        return path.to_vec();
    }
    let of_field = path.get(2).is_some_and(|key| key == FIELDS);
    path[..path.len().min(if of_field { 4 } else { 2 })].to_vec()
}

pub(crate) fn references_written(
    doc: &mut AutoCommit,
    document: &Document,
    hash: &ChangeHash,
) -> HashSet<(Id, Path)> {
    let mut found = HashSet::new();
    written_by(doc, hash, |map, key, action| {
        let value = match action {
            OpType::Put(value) => Some(value),
            OpType::MarkBegin(mark) => Some(&mark.value),
            OpType::Make(_) => None,
            _ => return,
        };
        let mut ids = value.into_iter().flat_map(scalar_ids).peekable();
        let mut named = key.into_iter().flat_map(|key| key_ids(map, key)).peekable();
        if ids.peek().is_none() && named.peek().is_none() {
            return;
        }
        let path: Path = map
            .iter()
            .map(String::as_str)
            .chain(key)
            .map(str::to_owned)
            .collect();
        if is_told(document, &path) {
            let place = place_of(&path);
            found.extend(ids.chain(named).map(|id| (id, place.clone())));
        }
    });
    found
}

impl Sought {
    pub(crate) fn is_empty(&self) -> bool {
        self.ids().next().is_none()
    }

    fn ids(&self) -> impl Iterator<Item = &Id> {
        self.own.iter().chain(&self.rows).chain(&self.shape)
    }
}

impl Mentions {
    fn stands(&self, id: &ActionId) -> bool {
        let mut undone = self.undone_by.get(id).into_iter().flatten();
        !undone.any(|undo| self.stands(undo))
    }

    fn unread(&mut self, actions: Vec<Action>, newer: bool) -> Vec<Arc<Writer>> {
        let mut found = Vec::new();
        for action in actions {
            #[cfg(test)]
            crate::tests::worked(1);
            self.read.insert(action.id.clone());
            let order = if newer {
                self.orders.1 += 1;
                self.orders.1
            } else {
                self.orders.0 -= 1;
                self.orders.0
            };
            if let Operation::Revert { reverted, .. } = &action.operation {
                for id in reverted {
                    let known = self.undone_by.entry(id.clone()).or_default();
                    known.push(action.id.clone());
                }
                continue;
            }
            if action.changes.is_empty() {
                continue;
            }
            let by = action.approver.unwrap_or(action.actor);
            found.push(Arc::new(Writer {
                id: action.id,
                order,
                is_agent: matches!(thread_of(&by), Actor::Agent { .. }),
                by,
                changes: action.changes,
            }));
        }
        found
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn read_mentions(&mut self, back_to: &ActionId) -> Result<(), Error> {
        let read = self.find_mentions(back_to);
        if read.is_err() {
            self.reviewed.mentions = Mentions::default();
        }
        read
    }

    fn find_mentions(&mut self, back_to: &ActionId) -> Result<(), Error> {
        let mut newer: Vec<Action> = Vec::new();
        let mut from: Option<ActionId> = None;
        if let Some(oldest) = self.reviewed.mentions.oldest.clone() {
            loop {
                let limit = batch_after(newer.len());
                let page = self.store.history(from.as_ref(), limit)?;
                let known = &self.reviewed.mentions.read;
                let count = newer.len() + page.len();
                let unread = page.into_iter();
                newer.extend(unread.take_while(|action| !known.contains(&action.id)));
                from = newer.last().map(|action| action.id.clone());
                if newer.len() < count || from.is_none() {
                    break;
                }
            }
            from = Some(oldest);
        }
        newer.reverse();
        let mentions = &mut self.reviewed.mentions;
        let mut found = mentions.unread(newer, true);
        let mut count = 0;
        while !self.reviewed.mentions.read.contains(back_to) {
            let page = self.store.history(from.as_ref(), batch_after(count))?;
            let Some(last) = page.last() else {
                break;
            };
            count += page.len();
            from = Some(last.id.clone());
            let mentions = &mut self.reviewed.mentions;
            mentions.oldest.clone_from(&from);
            found.extend(mentions.unread(page, false));
        }
        let mut documents: HashMap<Document, Vec<(Arc<Writer>, ChangeHash)>> = HashMap::new();
        for writer in found {
            for (document, hash) in &writer.changes {
                let known = documents.entry(document.clone()).or_default();
                known.push((writer.clone(), *hash));
            }
        }
        for (document, changes) in documents {
            let written = self.visiting(document.clone(), |w| {
                let doc = match w.doc(&document) {
                    Err(Error::NotFound) => return Ok(Vec::new()),
                    doc => doc?,
                };
                let found = changes.into_iter().map(|(writer, hash)| {
                    let found = references_written(doc, &document, &hash);
                    (writer, found)
                });
                Ok::<_, Error>(found.collect())
            })?;
            let of = &mut self.reviewed.mentions.of;
            for (writer, found) in written {
                for (id, path) in found {
                    of.entry(id).or_default().push(Arc::new(Reference {
                        writer: writer.clone(),
                        document: document.clone(),
                        path,
                    }));
                }
            }
        }
        Ok(())
    }

    fn holds(&mut self, reference: &Reference, id: Id, heads: Heads) -> Result<bool, Error> {
        #[cfg(test)]
        crate::tests::worked(1);
        match self.doc(&reference.document) {
            Err(Error::NotFound) => Ok(false),
            doc => Ok(ids_at(doc?, &reference.path, heads).contains(&id)),
        }
    }

    fn held_before(
        &mut self,
        reference: &Reference,
        hash: &ChangeHash,
        id: Id,
    ) -> Result<bool, Error> {
        let doc = self.doc(&reference.document)?;
        let before = doc.get_change_meta_by_hash(hash);
        let before = before.map(|change| change.deps.to_vec());
        self.holds(reference, id, Some(&before.unwrap_or_default()))
    }

    fn places_written(
        &mut self,
        document: &Document,
        hash: &ChangeHash,
    ) -> Result<Arc<HashSet<Path>>, Error> {
        if let Some(known) = self.reviewed.mentions.places.get(hash) {
            return Ok(known.clone());
        }
        let paths = written_paths(self.doc(document)?, hash).into_iter();
        let places = paths.map(|mut path| {
            path.pop_if(|last| last == DELETED);
            place_of(&path)
        });
        let places = Arc::new(places.collect::<HashSet<Path>>());
        let known = &mut self.reviewed.mentions.places;
        known.insert(*hash, places.clone());
        Ok(places)
    }

    fn moved_by(
        &mut self,
        writer: &Writer,
        gone: &HashMap<Document, BTreeMap<Path, Referred>>,
        id: Id,
    ) -> Result<Option<Arc<Writer>>, Error> {
        for (document, hash) in &writer.changes {
            let Some(gone) = gone.get(document) else {
                continue;
            };
            for place in self.places_written(document, hash)?.iter() {
                let within = gone.range(place.clone()..);
                let within = within.take_while(|(path, _)| path.starts_with(place));
                for (by, from) in within.map(|(_, from)| from) {
                    if self.held_before(from, hash, id)? && !self.holds(from, id, Some(&[*hash]))? {
                        return Ok(Some(by.clone()));
                    }
                }
            }
        }
        Ok(None)
    }

    fn standing(&mut self, id: Id) -> Result<Vec<Referred>, Error> {
        let known = self.reviewed.mentions.of.get(&id);
        let mut known = known.cloned().unwrap_or_default();
        known.sort_by(|a, b| {
            let of = |known: &Reference| (known.writer.order, known.document.key());
            of(a).cmp(&of(b)).then_with(|| a.path.cmp(&b.path))
        });
        let mut found: HashMap<(Document, Path), Vec<Referred>> = HashMap::new();
        let mut gone: HashMap<Document, BTreeMap<Path, Referred>> = HashMap::new();
        let mut moved: HashMap<ActionId, Option<Arc<Writer>>> = HashMap::new();
        for reference in known {
            let place = (reference.document.clone(), reference.path.clone());
            let mut writer = Some(reference.writer.clone());
            if let Some(by) = writer.take_if(|by| by.is_agent) {
                if !self.reviewed.mentions.stands(&by.id) {
                    continue;
                }
                writer = match moved.get(&by.id) {
                    Some(known) => known.clone(),
                    None => self.moved_by(&by, &gone, id)?,
                };
                moved.insert(by.id.clone(), writer.clone());
                let mut changes = by.changes.iter();
                if found.contains_key(&place)
                    && let Some((_, hash)) = changes.find(|(document, _)| *document == place.0)
                    && !self.held_before(&reference, hash, id)?
                {
                    found.remove(&place);
                }
            }
            if let Some(writer) = writer {
                let held = self.holds(&reference, id, None)?;
                let referred = (writer, reference);
                if held {
                    found.entry(place).or_default().push(referred);
                } else {
                    gone.entry(place.0).or_default().insert(place.1, referred);
                }
            }
        }
        Ok(found.into_values().flatten().collect())
    }

    fn is_meant(
        &mut self,
        sought: &Sought,
        (document, path): (&Document, &[String]),
        id: Id,
    ) -> Result<bool, Error> {
        let Some(table) = sought.table.as_ref().filter(|_| !sought.own.contains(&id)) else {
            return Ok(true);
        };
        let Some(meant) = ids_in(table.as_str()).next() else {
            return Ok(true);
        };
        let of_shape = sought.shape.contains(&id);
        let doc = self.doc(document)?;
        if let Document::Table(known) = document {
            let named = |entry: &[String]| ids_at(doc, entry, None).contains(&meant);
            return Ok(known == table
                || match cell_of(path) {
                    Some((_, field)) => {
                        let link = links_to(doc, &path[1], field);
                        !of_shape && link.as_deref() == Some(table.as_str())
                    }
                    None => named(&path[..path.len().min(3)]),
                });
        }
        let entry = together_at(doc, &path[..path.len().min(2)], None);
        let named: HashSet<Id> = entry.iter().flatten().copied().collect();
        let tables = self.every_table()?.into_iter().map(|table| table.id);
        let tables: Vec<(Id, BlockId)> = tables
            .filter_map(|table| {
                let id = ids_in(table.as_str()).next()?;
                Some((id, table))
            })
            .filter(|(id, _)| named.contains(id))
            .collect();
        for ids in entry.iter().filter(|ids| ids.contains(&id)) {
            let of_other = tables.iter().any(|(table, _)| ids.contains(table));
            let near = if of_other { ids } else { &named };
            if near.contains(&meant) {
                return Ok(true);
            }
            for (_, known) in tables
                .iter()
                .filter(|(id, _)| !of_shape && near.contains(id))
            {
                let doc = self.doc(&Document::Table(known.clone()))?;
                let fields = [BLOCKS, known.as_str(), FIELDS].map(str::to_owned);
                let fields = value_in(doc, &fields, None).into_iter();
                let mut fields = fields.flat_map(|(_, fields)| doc.keys(&fields));
                let is_link = |field: String| {
                    ids_in(&field).any(|field| near.contains(&field))
                        && links_to(doc, known.as_str(), &field).as_deref() == Some(table.as_str())
                };
                if fields.any(is_link) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn lives(&mut self, document: &Document) -> Result<bool, Error> {
        match document {
            Document::Page(page) => self.page_lives(page),
            Document::Table(table) => Ok(self.table_name(table)?.is_some()),
            Document::App(app) => {
                let views = match self.app_views(app) {
                    Err(Error::NotFound) => Vec::new(),
                    views => views?,
                };
                for (_, page) in views {
                    if self.page_lives(&page)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            _ => Ok(true),
        }
    }

    pub(crate) fn uses_of(&mut self, sought: &Sought) -> Result<Vec<Use>, Error> {
        let mut found = Vec::new();
        for id in sought.ids() {
            for (writer, reference) in self.standing(*id)? {
                let Reference { document, path, .. } = &*reference;
                if self.lives(document)? && self.is_meant(sought, (document, path), *id)? {
                    found.push(Use {
                        writer,
                        document: document.clone(),
                        place: told_of(document, path),
                    });
                }
            }
        }
        found.sort_by_key(|used| used.writer.order);
        Ok(found)
    }
}
