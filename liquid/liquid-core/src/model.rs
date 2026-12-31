use std::collections::{HashMap, HashSet};

use automerge::iter::MapRangeItem;
use automerge::transaction::Transactable;
use automerge::{
    ActorId, AutoCommit, AutomergeError, ChangeHash, LoadOptions, ObjId, ObjType, ROOT, ReadDoc,
    ScalarValue, ScalarValueRef, TextEncoding, Value, ValueRef,
};

use crate::sort_key::{Gone, Ordered, Spot, order};
use crate::{AreaId, AttachmentId, BlockId, Error, Media, PageId, Place, TextStyle, ViewId};

pub(crate) const OWNER: &str = "owner";
pub(crate) const AREAS: &str = "areas";
pub(crate) const PAGES: &str = "pages";
pub(crate) const BLOCKS: &str = "blocks";
pub(crate) const VIEWS: &str = "views";
pub(crate) const PURGED: &str = "purged";
pub(crate) const NAME: &str = "name";
pub(crate) const TITLE: &str = "title";
pub(crate) const PARENT: &str = "parent";
pub(crate) const SORT: &str = "sort";
pub(crate) const DELETED: &str = "deleted";
pub(crate) const LOST: &str = "lost";
pub(crate) const UNDONE: &str = "undone";
pub(crate) const KIND: &str = "kind";
pub(crate) const TEXT: &str = "text";
pub(crate) const BLOCK: &str = "block";
pub(crate) const STYLE: &str = "style";
pub(crate) const ROW_SORT: &str = "row-sort";
pub(crate) const ROW_FILTER: &str = "row-filter";
pub(crate) const LANGUAGE: &str = "language";
pub(crate) const TYPE: &str = "type";
pub(crate) const ATTACHMENT: &str = "attachment";
pub(crate) const SIZE: &str = "size";
pub(crate) const PLACES: &str = "tablePlaces";
pub(crate) const TABLES: &str = "tables";
pub(crate) const APPS: &str = "apps";
pub(crate) const TABLE: &str = "table";
pub(crate) const APP: &str = "app";
pub(crate) const AREA: &str = "area";
pub(crate) const PAGE: &str = "page";
pub(crate) const SPELLING: &str = "spelling";
pub(crate) const ICON: &str = "icon";
pub(crate) const TILE: &str = "tile";
pub(crate) const TEMPLATE: &str = "template";
pub(crate) const WRITTEN: &str = "written";
pub const GRID_COLUMNS: u8 = 12;
pub const MAX_TILE_ROWS: u16 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tile {
    pub column: u8,
    pub span: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<u16>,
}

impl Tile {
    pub(crate) fn fits(self, columns: u8) -> bool {
        self.span >= 1
            && self
                .column
                .checked_add(self.span)
                .is_some_and(|end| end <= columns)
            && self
                .rows
                .is_none_or(|rows| (1..=MAX_TILE_ROWS).contains(&rows))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub id: AreaId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageEntry {
    pub id: PageId,
    pub parent: Option<PageId>,
    pub title: String,
    pub icon: String,
    pub spelling: Option<String>,
    pub template: bool,
    pub protected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableEntry {
    pub app: Option<BlockId>,
    pub id: BlockId,
    pub area: AreaId,
    pub name: String,
    pub icon: String,
    pub protected: bool,
    pub template: Option<PageId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub id: ViewId,
    pub block: BlockId,
    pub title: String,
    pub kind: BlockKind,
    pub tabs: Vec<crate::Tab>,
    pub joined: Option<std::sync::Arc<crate::Joined>>,
    pub tile: Option<Tile>,
}

impl View {
    pub fn tables(&self) -> &[BlockId] {
        match &self.joined {
            Some(joined) => &joined.tables,
            None if self.kind == BlockKind::Database => std::slice::from_ref(&self.block),
            None => &[],
        }
    }

    pub(crate) fn joins(&self, table: &BlockId) -> bool {
        self.joined.is_some() && self.tables().contains(table)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Section,
    Database,
    Code,
    Media,
    Whiteboard,
    Calculation,
    Chart,
    Math,
    App,
    Conversation,
    Embed,
    Unknown(String),
}

impl BlockKind {
    pub(crate) fn of(name: Option<&str>) -> Self {
        match name {
            Some("section") => Self::Section,
            Some("database") => Self::Database,
            Some("code") => Self::Code,
            Some("media") => Self::Media,
            Some("whiteboard") => Self::Whiteboard,
            Some("calculation") => Self::Calculation,
            Some("chart") => Self::Chart,
            Some("math") => Self::Math,
            Some("app") => Self::App,
            Some("conversation") => Self::Conversation,
            Some("embed") => Self::Embed,
            other => Self::Unknown(other.unwrap_or_default().into()),
        }
    }

    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Section => "section",
            Self::Database => "database",
            Self::Code => "code",
            Self::Media => "media",
            Self::Whiteboard => "whiteboard",
            Self::Calculation => "calculation",
            Self::Chart => "chart",
            Self::Math => "math",
            Self::App => "app",
            Self::Conversation => "conversation",
            Self::Embed => "embed",
            Self::Unknown(name) => name,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub text: String,
    pub language: String,
}

#[allow(deprecated, reason = "One session writes every document as one actor")]
pub(crate) fn written_by(device: &ActorId, doc: AutoCommit) -> Result<AutoCommit, AutomergeError> {
    doc.with_actor(device.clone())
}

pub(crate) fn document(device: &ActorId) -> AutoCommit {
    let doc = AutoCommit::new_with_encoding(TextEncoding::Utf16CodeUnit);
    written_by(device, doc).expect("a new document has no other actor")
}

pub(crate) fn load(bytes: &[u8], device: &ActorId) -> Result<AutoCommit, Error> {
    let options = LoadOptions::new().text_encoding(TextEncoding::Utf16CodeUnit);
    let doc = AutoCommit::load_with_options(bytes, options)?;
    Ok(written_by(device, doc)?)
}

pub(crate) fn has_all(doc: &AutoCommit, heads: &[ChangeHash]) -> bool {
    heads
        .iter()
        .all(|hash| doc.get_change_by_hash(hash).is_some())
}

pub(crate) struct Earlier(AutoCommit);

impl std::ops::Deref for Earlier {
    type Target = AutoCommit;

    fn deref(&self) -> &AutoCommit {
        &self.0
    }
}

pub(crate) fn earlier(doc: &AutoCommit, heads: &[ChangeHash]) -> Result<Earlier, Error> {
    let mut then = doc.clone();
    show_at(&mut then, heads)?;
    Ok(Earlier(then))
}

pub(crate) fn show_at(doc: &mut AutoCommit, heads: &[ChangeHash]) -> Result<(), Error> {
    if let Some(gone) = heads
        .iter()
        .find(|hash| doc.get_change_meta_by_hash(hash).is_none())
    {
        return Err(AutomergeError::InvalidHash(*gone).into());
    }
    doc.isolate(heads);
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "A document that is kept must not hold what came later"
)]
pub(crate) fn only_until(doc: &mut AutoCommit, heads: &[ChangeHash]) -> Result<AutoCommit, Error> {
    let now = crate::root_map::heads(doc);
    let newest = now.iter().all(|hash| heads.contains(hash)) && has_all(doc, heads);
    Ok(if newest {
        doc.fork()
    } else {
        doc.fork_at(heads)?
    })
}

pub(crate) fn insert(
    doc: &mut AutoCommit,
    map: &str,
    id: &str,
    fields: &[(&str, &str)],
) -> Result<ObjId, Error> {
    let map = top(doc, map)?;
    insert_in(doc, &map, id, fields)
}

pub(crate) fn insert_in(
    doc: &mut AutoCommit,
    map: &ObjId,
    id: &str,
    fields: &[(&str, &str)],
) -> Result<ObjId, Error> {
    let entry = doc.put_object(map, id, ObjType::Map)?;
    for (key, value) in fields {
        doc.put(&entry, *key, *value)?;
    }
    doc.put(&entry, DELETED, false)?;
    Ok(entry)
}

pub(crate) fn top(doc: &AutoCommit, map: &str) -> Result<ObjId, Error> {
    child(doc, &ROOT, map).ok_or_else(|| Error::Document(format!("no top-level map {map}")))
}

pub(crate) fn child(doc: &AutoCommit, parent: &ObjId, key: &str) -> Option<ObjId> {
    match doc.get(parent, key).ok()? {
        Some((Value::Object(_), id)) => Some(id),
        _ => None,
    }
}

pub(crate) fn string(doc: &AutoCommit, obj: &ObjId, key: &str) -> Option<String> {
    match doc.get(obj, key).ok()? {
        Some((Value::Scalar(value), _)) => match value.as_ref() {
            ScalarValue::Str(text) => Some(text.to_string()),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn flag(doc: &AutoCommit, obj: &ObjId, key: &str) -> bool {
    matches!(
        doc.get(obj, key),
        Ok(Some((Value::Scalar(value), _))) if value.as_ref() == &ScalarValue::Boolean(true)
    )
}

pub(crate) fn deleted(doc: &AutoCommit, obj: &ObjId) -> bool {
    !matches!(
        doc.get(obj, DELETED),
        Ok(Some((Value::Scalar(value), _))) if value.as_ref() == &ScalarValue::Boolean(false)
    )
}

pub(crate) fn live(doc: &AutoCommit, map: &str, id: &str) -> Option<ObjId> {
    live_in(doc, &child(doc, &ROOT, map)?, id)
}

pub(crate) fn live_in(doc: &AutoCommit, map: &ObjId, id: &str) -> Option<ObjId> {
    let obj = child(doc, map, id)?;
    (!deleted(doc, &obj)).then_some(obj)
}

pub(crate) struct Entry {
    pub id: String,
    live: bool,
    pub merged: bool,
    fields: Vec<(String, String)>,
}

impl Entry {
    pub(crate) fn new(id: &str) -> Self {
        Self {
            id: id.to_string(),
            live: false,
            merged: false,
            fields: Vec::new(),
        }
    }

    pub(crate) fn take(&mut self, item: &MapRangeItem<'_>) {
        let key = &*item.key;
        self.merged |= item.conflict;
        match &item.value {
            ValueRef::Scalar(ScalarValueRef::Str(value)) => {
                self.fields.push((key.to_string(), value.to_string()));
            }
            ValueRef::Scalar(ScalarValueRef::Boolean(false)) if key == DELETED => self.live = true,
            ValueRef::Scalar(ScalarValueRef::Boolean(value)) => {
                self.fields.push((key.to_string(), value.to_string()));
            }
            ValueRef::Scalar(ScalarValueRef::Uint(value)) => {
                self.fields.push((key.to_string(), value.to_string()));
            }
            _ => {}
        }
    }

    pub(crate) fn is_live(&self) -> bool {
        self.live
    }

    pub(crate) fn get(&self, key: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(field, _)| field == key)
            .map(|(_, value)| value.as_str())
    }

    pub(crate) fn under<'a>(&'a self, prefix: &str) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.fields
            .iter()
            .filter_map(move |(field, value)| Some((field.strip_prefix(prefix)?, value.as_str())))
    }

    pub(crate) fn fields(&self) -> impl Iterator<Item = (&str, &str)> {
        let fields = self.fields.iter();
        fields.map(|(field, value)| (field.as_str(), value.as_str()))
    }

    pub(crate) fn sort(&self) -> Option<&str> {
        crate::sort_key::usable(self.get(SORT))
    }

    pub(crate) fn gone(&self) -> Option<Gone> {
        Some((self.sort()?.to_string(), self.id.clone()))
    }
}

impl Ordered for Entry {
    fn spot(&self) -> Spot<'_> {
        (self.sort(), &self.id)
    }
}

pub(crate) fn sorted(doc: &AutoCommit, map: &str) -> Vec<Entry> {
    match child(doc, &ROOT, map) {
        Some(top) => sorted_in(doc, &top),
        None => Vec::new(),
    }
}

pub(crate) fn entry(doc: &AutoCommit, map: &str, id: &str) -> Option<Entry> {
    let top = child(doc, &ROOT, map)?;
    entry_in(doc, &top, id)
}

pub(crate) fn stored_in(doc: &AutoCommit, map: &ObjId, id: &str) -> Option<Entry> {
    Some(read_entry(doc, id, &child(doc, map, id)?))
}

#[cfg(test)]
thread_local! {
    pub(crate) static ENTRIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn read_entry(doc: &AutoCommit, id: &str, obj: &ObjId) -> Entry {
    #[cfg(test)]
    ENTRIES.set(ENTRIES.get() + 1);
    let mut entry = Entry::new(id);
    for field in doc.map_range(obj, ..) {
        entry.take(&field);
    }
    entry
}

pub(crate) fn entry_in(doc: &AutoCommit, map: &ObjId, id: &str) -> Option<Entry> {
    stored_in(doc, map, id).filter(Entry::is_live)
}

fn every(doc: &AutoCommit, map: &ObjId) -> impl Iterator<Item = Entry> {
    doc.map_range(map, ..)
        .filter(|item| matches!(item.value, ValueRef::Object(ObjType::Map)))
        .map(|item| read_entry(doc, &item.key, &item.id()))
}

pub(crate) fn sorted_in(doc: &AutoCommit, map: &ObjId) -> Vec<Entry> {
    let mut entries: Vec<Entry> = every(doc, map).filter(Entry::is_live).collect();
    entries.sort_by(order);
    entries
}

#[derive(Default)]
pub(crate) struct Siblings {
    pub(crate) living: Vec<Entry>,
    pub(crate) gone: Vec<Gone>,
}

impl Siblings {
    pub(crate) fn read(doc: &AutoCommit, map: &ObjId, among: impl Fn(&Entry) -> bool) -> Self {
        Self::collect(every(doc, map).filter(among))
    }

    fn collect(entries: impl Iterator<Item = Entry>) -> Self {
        let (mut living, mut gone) = (Vec::new(), Vec::new());
        for entry in entries {
            match entry.is_live() {
                true => living.push(entry),
                false => gone.extend(entry.gone()),
            }
        }
        living.sort_by(order);
        gone.sort_by(order);
        Self { living, gone }
    }

    pub(crate) fn of(doc: &AutoCommit, map: &str) -> Self {
        let top = child(doc, &ROOT, map);
        top.map_or_else(Self::default, |top| Self::read(doc, &top, |_| true))
    }

    pub(crate) fn key(&self, place: Place<&str>) -> Result<String, Error> {
        crate::sort_key::at(&self.living, &self.gone, place)
    }
}

pub(crate) fn placements(doc: &AutoCommit, map: &str) -> Vec<(String, Option<String>, bool)> {
    let Some(top) = child(doc, &ROOT, map) else {
        return Vec::new();
    };
    doc.map_range(&top, ..)
        .filter(|item| matches!(item.value, ValueRef::Object(ObjType::Map)))
        .map(|item| {
            let obj = item.id();
            (
                item.key.to_string(),
                string(doc, &obj, PARENT),
                deleted(doc, &obj),
            )
        })
        .collect()
}

pub(crate) fn mark_deleted(doc: &mut AutoCommit, obj: &ObjId) -> Result<(), Error> {
    Ok(doc.put(obj, DELETED, true)?)
}

pub(crate) fn is_purged(doc: &AutoCommit, map: &str, id: &str) -> bool {
    child(doc, &ROOT, map)
        .and_then(|map| child(doc, &map, id))
        .is_some_and(|entry| string(doc, &entry, PURGED).is_some())
}

pub(crate) fn mark_purged(doc: &mut AutoCommit, map: &str, id: &str) -> Result<(), Error> {
    if let Some(map) = child(doc, &ROOT, map)
        && let Some(entry) = child(doc, &map, id)
        && string(doc, &entry, PURGED).is_none()
    {
        doc.put(&entry, PURGED, "true")?;
    }
    Ok(())
}

pub(crate) fn purged(doc: &AutoCommit, map: &str) -> Vec<String> {
    placements(doc, map)
        .into_iter()
        .map(|(id, _, _)| id)
        .filter(|id| is_purged(doc, map, id))
        .collect()
}

pub(crate) fn children(doc: &AutoCommit, map: &str) -> Vec<(String, ObjId)> {
    child(doc, &ROOT, map).map_or_else(Vec::new, |map| {
        let entries = doc.map_range(&map, ..);
        entries
            .map(|entry| (entry.key.to_string(), entry.id()))
            .collect()
    })
}

pub(crate) fn holders(doc: &AutoCommit, view: &ObjId) -> Vec<(&'static str, String)> {
    let joined: Vec<_> = crate::joined::tables_of(doc, view)
        .map(|table| (TABLES, table))
        .collect();
    if !joined.is_empty() {
        return joined;
    }
    let shown = [(TABLE, TABLES), (APP, APPS)].into_iter();
    shown
        .filter_map(|(key, map)| Some((map, string(doc, view, key)?)))
        .collect()
}

pub(crate) fn showing(doc: &AutoCommit, blocks: &HashSet<String>) -> Vec<String> {
    let shows = |view: &ObjId| {
        let holders = holders(doc, view);
        !holders.is_empty() && holders.iter().all(|(_, block)| blocks.contains(block))
    };
    let views = children(doc, VIEWS).into_iter();
    views
        .filter(|(_, view)| shows(view))
        .map(|(id, _)| id)
        .collect()
}

pub(crate) fn is_lost(doc: &AutoCommit, obj: &ObjId) -> bool {
    deleted(doc, obj) && matches!(doc.get(obj, LOST), Ok(Some(_)))
}

pub(crate) fn mark_lost(doc: &mut AutoCommit, obj: &ObjId, lost: bool) -> Result<(), Error> {
    if lost {
        doc.put(obj, LOST, true)?;
    } else {
        doc.delete(obj, LOST)?;
    }
    Ok(doc.put(obj, DELETED, lost)?)
}

pub(crate) fn mark_undone(doc: &mut AutoCommit, obj: &ObjId) -> Result<(), Error> {
    doc.put(obj, UNDONE, true)?;
    mark_deleted(doc, obj)
}

pub(crate) fn is_undone(doc: &AutoCommit, obj: &ObjId) -> bool {
    deleted(doc, obj) && matches!(doc.get(obj, UNDONE), Ok(Some(_)))
}

pub(crate) fn revive(doc: &mut AutoCommit, obj: &ObjId) -> Result<(), Error> {
    if is_undone(doc, obj) {
        doc.delete(obj, UNDONE)?;
    }
    Ok(doc.put(obj, DELETED, false)?)
}

fn siblings(
    doc: &AutoCommit,
    map: &ObjId,
    parent: Option<&str>,
    id: &str,
    place: &Place<&str>,
) -> Siblings {
    let pages = child(doc, &ROOT, PAGES);
    let places = child(doc, &ROOT, PLACES);
    if pages.as_ref() != Some(map) && places.as_ref() != Some(map) {
        return Siblings::read(doc, map, |entry| {
            entry.id != id && parent_of(doc, entry) == parent
        });
    }
    let maps = pages.iter().chain(&places);
    let entries = maps.flat_map(|map| every(doc, map)).filter(|entry| {
        entry.id != id
            && (entry.get(PARENT) == parent || parent.is_none() && parent_of(doc, entry).is_none())
    });
    if *place == Place::Last {
        return Siblings::collect(entries.max_by(order).into_iter());
    }
    Siblings::collect(entries)
}

pub(crate) fn parent_of<'a>(doc: &AutoCommit, entry: &'a Entry) -> Option<&'a str> {
    let parent = entry.get(PARENT)?;
    live(doc, PAGES, parent).map(|_| parent)
}

pub(crate) fn live_parent<'a>(
    doc: &AutoCommit,
    parent: Option<&'a PageId>,
) -> Result<Option<&'a str>, Error> {
    match parent.map(PageId::as_str) {
        Some(parent) if live(doc, PAGES, parent).is_none() => Err(Error::NotFound),
        parent => Ok(parent),
    }
}

pub(crate) fn insert_at(
    doc: &mut AutoCommit,
    map: &ObjId,
    siblings: &Siblings,
    place: Place<&str>,
    id: &str,
    fields: &[(&str, &str)],
) -> Result<ObjId, Error> {
    let sort = siblings.key(place)?;
    let entry = insert_in(doc, map, id, fields)?;
    doc.put(&entry, SORT, sort)?;
    Ok(entry)
}

pub(crate) fn insert_under(
    doc: &mut AutoCommit,
    map: &ObjId,
    id: &str,
    parent: Option<&str>,
    place: Place<&str>,
    fields: &[(&str, &str)],
) -> Result<ObjId, Error> {
    let siblings = siblings(doc, map, parent, id, &place);
    let entry = insert_at(doc, map, &siblings, place, id, fields)?;
    if let Some(parent) = parent {
        doc.put(&entry, PARENT, parent)?;
    }
    Ok(entry)
}

pub(crate) type LastKeys = HashMap<Option<String>, Option<String>>;

pub(crate) fn insert_last(
    doc: &mut AutoCommit,
    map: &ObjId,
    id: &str,
    parent: Option<&str>,
    last: &mut LastKeys,
    fields: &[(&str, &str)],
) -> Result<(), Error> {
    let above = parent.map(str::to_string);
    let sort = match last.get(&above) {
        Some(key) => crate::sort_key::between(key.as_deref(), None)?,
        None => siblings(doc, map, parent, id, &Place::Last).key(Place::Last)?,
    };
    let entry = insert_in(doc, map, id, fields)?;
    doc.put(&entry, SORT, sort.as_str())?;
    if let Some(parent) = parent {
        doc.put(&entry, PARENT, parent)?;
    }
    last.insert(above, Some(sort));
    last.insert(Some(id.to_string()), None);
    Ok(())
}

pub(crate) fn move_under(
    doc: &mut AutoCommit,
    map: &ObjId,
    id: &str,
    parent: Option<&str>,
    place: Place<&str>,
) -> Result<(), Error> {
    let entry = live_in(doc, map, id).ok_or(Error::NotFound)?;
    let sort = siblings(doc, map, parent, id, &place).key(place)?;
    match parent {
        Some(parent) => doc.put(&entry, PARENT, parent)?,
        None if doc.get(&entry, PARENT)?.is_some() => doc.delete(&entry, PARENT)?,
        None => {}
    }
    Ok(doc.put(&entry, SORT, sort)?)
}

pub(crate) fn areas(doc: &AutoCommit) -> Vec<Area> {
    sorted(doc, AREAS)
        .into_iter()
        .map(|entry| Area {
            id: AreaId::stored(&entry.id),
            name: entry.get(NAME).unwrap_or_default().to_string(),
        })
        .collect()
}

pub(crate) fn shown(doc: &AutoCommit, map: &str, id: &str) -> Option<ObjId> {
    let entry = live(doc, map, id)?;
    let within = (map == TABLES).then(|| string(doc, &entry, AREA)).flatten();
    let gone = within
        .and_then(|area| child(doc, &child(doc, &ROOT, AREAS)?, &area))
        .is_some_and(|area| deleted(doc, &area));
    (!gone).then_some(entry)
}

pub(crate) fn tables(doc: &AutoCommit) -> Vec<TableEntry> {
    let areas = placements(doc, AREAS).into_iter();
    let gone: HashSet<String> = areas
        .filter_map(|(area, _, deleted)| deleted.then_some(area))
        .collect();
    let within = |entry: &Entry| entry.get(AREA).is_none_or(|area| !gone.contains(area));
    sorted(doc, TABLES)
        .into_iter()
        .filter(within)
        .map(|entry| TableEntry {
            app: entry.get(crate::app::OWNING_APP).map(BlockId::stored),
            id: BlockId::stored(&entry.id),
            area: AreaId::stored(entry.get(AREA).unwrap_or_default()),
            name: entry.get(NAME).unwrap_or_default().to_string(),
            icon: entry.get(ICON).unwrap_or_default().to_string(),
            protected: entry.get(crate::role::PROTECTED) == Some("true"),
            template: entry.get(TEMPLATE).map(PageId::stored),
        })
        .collect()
}

fn page_of(entry: &Entry, parent: Option<&str>) -> PageEntry {
    PageEntry {
        id: PageId::stored(&entry.id),
        parent: parent.map(PageId::stored),
        title: entry.get(TITLE).unwrap_or_default().to_string(),
        icon: entry.get(ICON).unwrap_or_default().to_string(),
        spelling: entry.get(SPELLING).map(str::to_owned),
        template: entry.get(TEMPLATE) == Some("true"),
        protected: entry.get(crate::role::PROTECTED) == Some("true"),
    }
}

pub(crate) fn page(doc: &AutoCommit, page: &str) -> Option<PageEntry> {
    let entry = entry(doc, PAGES, page)?;
    Some(page_of(&entry, parent_of(doc, &entry)))
}

pub(crate) fn any_page(doc: &AutoCommit, page: &PageId) -> Option<PageEntry> {
    let entry = stored_in(doc, &child(doc, &ROOT, PAGES)?, page.as_str())?;
    Some(page_of(&entry, None))
}

pub(crate) fn pages(doc: &AutoCommit) -> Vec<PageEntry> {
    page_tree(&sorted(doc, PAGES))
}

pub(crate) fn page_tree(entries: &[Entry]) -> Vec<PageEntry> {
    let known: HashSet<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
    let parent = |entry| Entry::get(entry, PARENT).filter(|parent| known.contains(parent));
    let entries = entries.iter().map(|entry| page_of(entry, parent(entry)));
    let all: Vec<PageEntry> = entries.collect();
    let mut children: HashMap<Option<String>, Vec<PageEntry>> = HashMap::new();
    for page in &all {
        let parent = page
            .parent
            .as_ref()
            .map(|parent| parent.as_str().to_string());
        children.entry(parent).or_default().push(page.clone());
    }
    let mut tree = Vec::new();
    let mut pending: Vec<PageEntry> = children.remove(&None).unwrap_or_default();
    pending.reverse();
    while let Some(entry) = pending.pop() {
        if let Some(mut nested) = children.remove(&Some(entry.id.as_str().to_string())) {
            nested.reverse();
            pending.extend(nested);
        }
        tree.push(entry);
    }
    let stray: Vec<PageEntry> = {
        let reached: HashSet<&str> = tree.iter().map(|page| page.id.as_str()).collect();
        all.iter()
            .filter(|page| !reached.contains(page.id.as_str()))
            .map(|page| PageEntry {
                parent: None,
                ..page.clone()
            })
            .collect()
    };
    tree.extend(stray);
    tree
}

pub(crate) fn section(doc: &AutoCommit, block: &str) -> Option<Vec<crate::Paragraph>> {
    let entry = of_kind(doc, block, BlockKind::Section)?;
    crate::section::paragraphs(doc, &child(doc, &entry, TEXT)?).ok()
}

pub(crate) fn section_at(
    doc: &AutoCommit,
    block: &str,
    heads: &[ChangeHash],
) -> Option<Vec<crate::Paragraph>> {
    let spans = doc
        .spans_at(section_text_at(doc, block, heads)?, heads)
        .ok()?;
    Some(crate::section::paragraphs_in(spans))
}

pub(crate) fn section_text_at(
    doc: &AutoCommit,
    block: &str,
    heads: &[ChangeHash],
) -> Option<ObjId> {
    let child = |parent: &ObjId, key: &str| match doc.get_at(parent, key, heads).ok()?? {
        (Value::Object(_), id) => Some(id),
        _ => None,
    };
    let entry = child(&child(&ROOT, BLOCKS)?, block)?;
    let (deleted, _) = doc.get_at(&entry, DELETED, heads).ok()??;
    let (kind, _) = doc.get_at(&entry, KIND, heads).ok()??;
    let is_section = BlockKind::of(kind.as_str()) == BlockKind::Section;
    if deleted.as_bool() != Some(false) || !is_section {
        return None;
    }
    child(&entry, TEXT)
}

pub(crate) fn section_object(doc: &AutoCommit, block: &str) -> Option<ObjId> {
    let entry = of_kind(doc, block, BlockKind::Section)?;
    child(doc, &entry, TEXT)
}

pub(crate) fn section_text(doc: &AutoCommit, block: &str) -> Option<String> {
    crate::section::plain(doc, &section_object(doc, block)?, |_| {}).ok()
}

pub(crate) fn code(doc: &AutoCommit, block: &str) -> Option<Code> {
    let entry = of_kind(doc, block, BlockKind::Code)?;
    Some(Code {
        text: doc.text(&child(doc, &entry, TEXT)?).ok()?,
        language: string(doc, &entry, LANGUAGE).unwrap_or_default(),
    })
}

pub(crate) fn math(doc: &AutoCommit, block: &str) -> Option<String> {
    let entry = of_kind(doc, block, BlockKind::Math)?;
    doc.text(&child(doc, &entry, TEXT)?).ok()
}

pub(crate) fn media(doc: &AutoCommit, block: &str) -> Option<Media> {
    file(doc, &of_kind(doc, block, BlockKind::Media)?)
}

pub(crate) fn file(doc: &AutoCommit, obj: &ObjId) -> Option<Media> {
    let size = match doc.get(obj, SIZE).ok()? {
        Some((Value::Scalar(value), _)) => match value.as_ref() {
            ScalarValue::Uint(size) => *size,
            _ => return None,
        },
        _ => return None,
    };
    Some(Media {
        name: string(doc, obj, NAME)?,
        media_type: string(doc, obj, TYPE).unwrap_or_default(),
        attachment: AttachmentId::parse(&string(doc, obj, ATTACHMENT)?)?,
        size,
    })
}

pub(crate) fn put_file(doc: &mut AutoCommit, obj: &ObjId, file: &Media) -> Result<(), Error> {
    doc.put(obj, NAME, file.name.as_str())?;
    doc.put(obj, TYPE, file.media_type.as_str())?;
    doc.put(obj, ATTACHMENT, file.attachment.as_str())?;
    doc.put(obj, SIZE, file.size)?;
    Ok(())
}

pub(crate) fn of_kind(doc: &AutoCommit, block: &str, kind: BlockKind) -> Option<ObjId> {
    let entry = live(doc, BLOCKS, block)?;
    (BlockKind::of(string(doc, &entry, KIND).as_deref()) == kind
        && !matches!(kind, BlockKind::Unknown(_)))
    .then_some(entry)
}

pub(crate) fn on_boundary(doc: &AutoCommit, text: &ObjId, at: usize) -> bool {
    let element = |unit: usize| doc.get(text, unit).ok().flatten().map(|(_, id)| id);
    let length = doc.length(text);
    at == 0 || at == length || (at < length && element(at - 1) != element(at))
}

pub(crate) fn style_name(style: TextStyle) -> Result<String, Error> {
    Ok(match style {
        TextStyle::Paragraph => "paragraph".into(),
        TextStyle::Heading(level @ 1..=3) => format!("heading{level}"),
        TextStyle::Heading(_) => return Err(Error::OutOfRange),
        TextStyle::Bullet => "bullet".into(),
        TextStyle::Numbered => "numbered".into(),
        TextStyle::Todo { done: false } => "todo".into(),
        TextStyle::Todo { done: true } => "done".into(),
        TextStyle::Quote => "quote".into(),
        TextStyle::Toggle { open: true } => "toggle".into(),
        TextStyle::Toggle { open: false } => "folded".into(),
    })
}

pub(crate) fn style(name: Option<&str>) -> TextStyle {
    match name {
        Some("heading1") => TextStyle::Heading(1),
        Some("heading2") => TextStyle::Heading(2),
        Some("heading3") => TextStyle::Heading(3),
        Some("bullet") => TextStyle::Bullet,
        Some("numbered") => TextStyle::Numbered,
        Some("todo") => TextStyle::Todo { done: false },
        Some("done") => TextStyle::Todo { done: true },
        Some("quote") => TextStyle::Quote,
        Some("toggle") => TextStyle::Toggle { open: true },
        Some("folded") => TextStyle::Toggle { open: false },
        _ => TextStyle::Paragraph,
    }
}
