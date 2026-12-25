use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use automerge::legacy::OpType;
use automerge::{AutoCommit, ChangeHash, ObjType, ReadDoc, ScalarValue, Value};

use crate::automation::{ATTENTION, LAST};
use crate::database::{CELLS, FIELDS, LINK, OPTIONS, ROWS};
use crate::link_index::LINKS;
use crate::model::{self, APPS, BLOCKS, DELETED, SORT, TABLES, TEXT, VIEWS};
use crate::proposal::PROPOSALS;
use crate::review_lines::thread_of;
use crate::review_stand::{
    CELL, Found, Heads, Path, cell_of, deletions, is_aside, of_cell, read, value_in,
};
use crate::revision::batch_after;
use crate::revision_changes::{object, written_by};
use crate::revision_undo::undone_by;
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
}

type Place = (Document, Path);
type Changed = (Arc<Writer>, ChangeHash);

struct Reference {
    writer: Arc<Writer>,
    hash: ChangeHash,
    place: Place,
}

struct Step {
    writer: Arc<Writer>,
    puts: Vec<Arc<Reference>>,
    takes: Vec<(Place, ChangeHash)>,
}

#[derive(Default)]
struct Slot {
    owners: Vec<Arc<Writer>>,
    last_owners: Vec<Arc<Writer>>,
    puts: Vec<ChangeHash>,
    since: i64,
    is_loose: bool,
}

impl Slot {
    fn own(&mut self, owners: &[Arc<Writer>]) {
        for owner in owners {
            if !self.owners.iter().any(|known| known.id == owner.id) {
                self.owners.push(owner.clone());
            }
        }
    }
}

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
    takes: HashMap<Document, HashMap<Path, Vec<Changed>>>,
    reverts: BTreeMap<i64, (ActionId, Vec<ActionId>)>,
    undone: HashSet<ActionId>,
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
    !is_record && !is_place && !is_aside(last) && !first.starts_with(crate::template_read::ORIGIN)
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

fn may_take(map: &[String], key: Option<&str>, action: &OpType) -> bool {
    match action {
        OpType::Put(_) => key.is_some() || map.last().is_none_or(|last| last != TEXT),
        OpType::Increment(_) | OpType::MarkEnd(_) => false,
        _ => true,
    }
}

#[derive(Default)]
pub(crate) struct Referred {
    pub(crate) puts: HashSet<(Id, Path)>,
    takes: HashSet<Path>,
}

pub(crate) fn references_written(
    doc: &mut AutoCommit,
    document: &Document,
    hash: &ChangeHash,
) -> Referred {
    let mut found = Referred::default();
    written_by(doc, hash, |map, key, action| {
        let path = || -> Path {
            let path = map.iter().map(String::as_str).chain(key);
            path.map(str::to_owned).collect()
        };
        if may_take(map, key, action) {
            let mut path = path();
            path.pop_if(|last| last == DELETED);
            found.takes.insert(place_of(&path));
        }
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
        let path = path();
        if is_told(document, &path) {
            let place = place_of(&path);
            let puts = ids.chain(named).map(|id| (id, place.clone()));
            found.puts.extend(puts);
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
    fn unread(&mut self, actions: Vec<Action>, newer: bool) -> Vec<(Document, Changed)> {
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
            if let Operation::Revert { reverted, .. } = action.operation {
                self.reverts.insert(order, (action.id, reverted));
                continue;
            }
            let by = action.approver.unwrap_or(action.actor);
            let writer = Arc::new(Writer {
                id: action.id,
                order,
                is_agent: matches!(thread_of(&by), Actor::Agent { .. }),
                by,
            });
            let changes = action.changes.into_iter();
            found.extend(changes.map(|(document, hash)| (document, (writer.clone(), hash))));
        }
        let reverts = self.reverts.values().rev();
        let undone = undone_by(reverts.map(|(id, reverted)| (id, &reverted[..])));
        self.undone = undone.into_iter().cloned().collect();
        found
    }

    fn steps(&self, id: Id) -> BTreeMap<i64, Step> {
        let puts = self.of.get(&id).into_iter().flatten();
        let puts = puts.filter(|put| !self.undone.contains(&put.writer.id));
        let mut steps: BTreeMap<i64, Step> = BTreeMap::new();
        fn step<'a>(steps: &'a mut BTreeMap<i64, Step>, writer: &Arc<Writer>) -> &'a mut Step {
            steps.entry(writer.order).or_insert_with(|| Step {
                writer: writer.clone(),
                puts: Vec::new(),
                takes: Vec::new(),
            })
        }
        let mut first: HashMap<&Place, i64> = HashMap::new();
        for put in puts {
            let known = first.entry(&put.place).or_insert(put.writer.order);
            *known = put.writer.order.min(*known);
            step(&mut steps, &put.writer).puts.push(put.clone());
        }
        for (place, first) in first {
            let Some(takes) = self.takes.get(&place.0) else {
                continue;
            };
            let within = (1..=place.1.len()).filter_map(|end| takes.get(&place.1[..end]));
            for (writer, hash) in within.flatten() {
                if writer.order > first && !self.undone.contains(&writer.id) {
                    let takes = &mut step(&mut steps, writer).takes;
                    takes.push((place.clone(), *hash));
                }
            }
        }
        for step in steps.values_mut() {
            step.puts
                .sort_by_cached_key(|put| (put.place.0.key(), put.place.1.clone()));
            step.takes
                .sort_by_cached_key(|(place, _)| (place.0.key(), place.1.clone()));
        }
        steps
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
        let mut documents: HashMap<Document, Vec<Changed>> = HashMap::new();
        for (document, changed) in found {
            documents.entry(document).or_default().push(changed);
        }
        for (document, changes) in documents {
            let written = self.visiting(document.clone(), |w| {
                let doc = match w.doc(&document) {
                    Err(Error::NotFound) => return Ok(Vec::new()),
                    doc => doc?,
                };
                let found = changes.into_iter().map(|(writer, hash)| {
                    let found = references_written(doc, &document, &hash);
                    (writer, hash, found)
                });
                Ok::<_, Error>(found.collect())
            })?;
            let mentions = &mut self.reviewed.mentions;
            for (writer, hash, found) in written {
                for (id, path) in found.puts {
                    let known = mentions.of.entry(id).or_default();
                    known.push(Arc::new(Reference {
                        writer: writer.clone(),
                        hash,
                        place: (document.clone(), path),
                    }));
                }
                let takes = mentions.takes.entry(document.clone()).or_default();
                for path in found.takes {
                    let known = takes.entry(path).or_default();
                    known.push((writer.clone(), hash));
                }
            }
        }
        Ok(())
    }

    fn place_holds(
        &mut self,
        (document, path): &Place,
        id: Id,
        heads: Heads,
    ) -> Result<bool, Error> {
        #[cfg(test)]
        crate::tests::worked(1);
        match self.doc(document) {
            Err(Error::NotFound) => Ok(false),
            doc => Ok(ids_at(doc?, path, heads).contains(&id)),
        }
    }

    fn uses_standing(&mut self, id: Id) -> Result<Vec<(Arc<Writer>, Place)>, Error> {
        let mut slots: BTreeMap<(String, Path), (Document, Slot)> = BTreeMap::new();
        let key = |(document, path): &Place| (document.key(), path.clone());
        for step in self.reviewed.mentions.steps(id).into_values() {
            let mut lost: Vec<Arc<Writer>> = Vec::new();
            let mut since = i64::MAX;
            for (place, hash) in step.takes {
                let Some((_, slot)) = slots.get_mut(&key(&place)) else {
                    continue;
                };
                let is_owned = !slot.puts.is_empty() && !slot.owners.is_empty();
                let seen: Vec<ChangeHash> = slot.puts.iter().copied().chain([hash]).collect();
                if !is_owned || self.place_holds(&place, id, Some(&seen))? {
                    continue;
                }
                slot.puts.clear();
                if step.writer.is_agent {
                    slot.is_loose = true;
                    since = since.min(slot.since);
                    lost.extend(slot.owners.iter().cloned());
                } else {
                    slot.last_owners = std::mem::take(&mut slot.owners);
                }
            }
            if step.writer.is_agent {
                let known = slots.values_mut().map(|(_, slot)| slot);
                let mut is_handed_on = !step.puts.is_empty();
                if is_handed_on {
                    let loose = known.filter(|slot| slot.is_loose);
                    lost = loose.flat_map(|slot| slot.owners.clone()).collect();
                } else if !lost.is_empty() {
                    let is_copy = |slot: &&mut Slot| {
                        slot.owners.is_empty() && !slot.puts.is_empty() && slot.since > since
                    };
                    for slot in known.filter(is_copy) {
                        slot.own(&lost);
                        is_handed_on = true;
                    }
                }
                if is_handed_on {
                    let known = slots.values_mut();
                    known.for_each(|(_, slot)| slot.is_loose = false);
                }
            }
            for put in step.puts {
                let place = slots.entry(key(&put.place));
                let (_, slot) = place.or_insert_with(|| (put.place.0.clone(), Slot::default()));
                if !step.writer.is_agent {
                    if slot.puts.is_empty() {
                        slot.owners.clear();
                    }
                    slot.own(std::slice::from_ref(&step.writer));
                } else if slot.owners.is_empty() {
                    slot.own(&lost);
                }
                slot.puts.push(put.hash);
                slot.since = step.writer.order;
            }
        }
        let mut found = Vec::new();
        for ((_, path), (document, slot)) in slots {
            let place = (document, path);
            let owners = match slot.owners.is_empty() && slot.puts.is_empty() {
                true => slot.last_owners,
                false => slot.owners,
            };
            if !owners.is_empty() && self.place_holds(&place, id, None)? {
                let owners = owners.into_iter();
                found.extend(owners.map(|owner| (owner, place.clone())));
            }
        }
        Ok(found)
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
        let doc = self.doc(document)?;
        if let Document::Table(known) = document {
            let named = |entry: &[String]| ids_at(doc, entry, None).contains(&meant);
            return Ok(known == table
                || match cell_of(path) {
                    Some((_, field)) => {
                        let link = links_to(doc, &path[1], field);
                        link.as_deref() == Some(table.as_str())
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
            for (_, known) in tables.iter().filter(|(id, _)| near.contains(id)) {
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
            for (writer, (document, path)) in self.uses_standing(*id)? {
                if self.lives(&document)? && self.is_meant(sought, (&document, &path), *id)? {
                    let place = told_of(&document, &path);
                    found.push(Use {
                        writer,
                        document,
                        place,
                    });
                }
            }
        }
        found.sort_by_cached_key(|used| {
            (used.writer.order, used.document.key(), used.place.clone())
        });
        Ok(found)
    }
}
