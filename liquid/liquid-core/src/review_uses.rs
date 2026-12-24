use std::collections::{HashMap, HashSet};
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
use crate::revision_changes::{object, written_by};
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
    ids: &mut HashSet<Id>,
) {
    let (value, id) = found;
    match value {
        Value::Scalar(value) => ids.extend(scalar_ids(value)),
        Value::Object(ObjType::Text) => {
            let marks = match heads {
                Some(heads) => doc.marks_at(id, heads),
                None => doc.marks(id),
            };
            let marks = marks.unwrap_or_default();
            ids.extend(marks.iter().flat_map(|mark| scalar_ids(mark.value())));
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
                    ids.extend(key_ids(path, &key));
                    path.push(key);
                    gathered(doc, (path, &held), heads, ids);
                    path.pop();
                }
            }
        }
    }
}

fn ids_at(doc: &AutoCommit, place: &[String], heads: Heads) -> HashSet<Id> {
    let mut ids = HashSet::new();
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
                ids.extend(key_ids(map, key));
            }
            gathered(doc, (&mut path, &found), heads, &mut ids);
        }
    }
    ids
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

    fn is_meant(&self, doc: &AutoCommit, (document, path): (&Document, &[String]), id: Id) -> bool {
        let Some(table) = self.table.as_ref().filter(|_| !self.own.contains(&id)) else {
            return true;
        };
        let names_it = |entry: &[String]| {
            let held = ids_at(doc, entry, None);
            ids_in(table.as_str()).all(|table| held.contains(&table))
        };
        let of_shape = self.shape.contains(&id);
        match document {
            Document::Table(known) if known == table => true,
            Document::Table(_) => match cell_of(path) {
                Some((_, field)) => {
                    let field = object(doc, &[BLOCKS, &path[1], FIELDS, field]);
                    let link = field.and_then(|field| model::string(doc, &field, LINK));
                    !of_shape && link.as_deref() == Some(table.as_str())
                }
                None => names_it(&path[..path.len().min(3)]),
            },
            Document::Page(_) if of_shape && path[0] == VIEWS => {
                names_it(&path[..path.len().min(2)])
            }
            _ => true,
        }
    }
}

impl Mentions {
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
            if action.changes.is_empty() || matches!(action.operation, Operation::Revert { .. }) {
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

    fn moved_by(&mut self, writer: &Writer, from: &Reference, id: Id) -> Result<bool, Error> {
        let changed = writer.changes.iter();
        for (_, hash) in changed.filter(|(document, _)| *document == from.document) {
            let doc = self.doc(&from.document)?;
            let before = doc.get_change_meta_by_hash(hash);
            let before = before.map(|change| change.deps.to_vec());
            if self.holds(from, id, Some(&before.unwrap_or_default()))?
                && !self.holds(from, id, Some(&[*hash]))?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn standing(&mut self, id: Id) -> Result<Vec<Referred>, Error> {
        let known = self.reviewed.mentions.of.get(&id);
        let mut known = known.cloned().unwrap_or_default();
        known.sort_by(|a, b| {
            let of = |known: &Reference| (known.writer.order, known.document.key());
            of(a).cmp(&of(b)).then_with(|| a.path.cmp(&b.path))
        });
        let mut found = Vec::new();
        let mut gone: Vec<Referred> = Vec::new();
        for reference in known {
            let mut writer = Some(reference.writer.clone());
            if reference.writer.is_agent {
                writer = None;
                for (by, from) in &gone {
                    if self.moved_by(&reference.writer, from, id)? {
                        writer = Some(by.clone());
                        break;
                    }
                }
            }
            if let Some(writer) = writer {
                let held = self.holds(&reference, id, None)?;
                let into = if held { &mut found } else { &mut gone };
                into.push((writer, reference));
            }
        }
        Ok(found)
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
                if self.lives(document)?
                    && sought.is_meant(self.doc(document)?, (document, path), *id)
                {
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
