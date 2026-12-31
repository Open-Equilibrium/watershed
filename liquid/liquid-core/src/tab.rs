use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ReadDoc};
use serde::{Deserialize, Serialize};

use crate::joined::table_column;
use crate::model::{self, NAME, ROW_FILTER, ROW_SORT, SORT, Siblings};
use crate::template::Names;
use crate::{
    Cell, Database, Error, Field, FieldId, FieldKind, Filter, GroupUnit, MAX_OPTIONS, Place, Sort,
    TabId,
};

pub const MAX_TABS: usize = 50;

pub(crate) const TABS: &str = "tabs";
const LAYOUT: &str = "layout";
const GROUP: &str = "group";
const DATE: &str = "date";
const GROUP_UNIT: &str = "group-unit";
const CARDS: &str = "cards";
const WEEK: &str = "week";
const TOTALS: &str = "totals";
const SUB_GROUP: &str = "sub-group";
const LIMIT: &str = "limit/";
const HIDDEN: &str = "hidden/";
const FOLDED: &str = "folded/";
const SUB_FOLDED: &str = "sub-folded/";
const EMPTY_GROUPS: &str = "empty-groups/";
const MAX_LIMIT: u32 = 100_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    #[default]
    Table,
    Board,
    Calendar,
}

impl Layout {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::Board => "board",
            Self::Calendar => "calendar",
        }
    }

    fn of(key: Option<&str>) -> Self {
        match key {
            Some("board") => Self::Board,
            Some("calendar") => Self::Calendar,
            _ => Self::Table,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupLimit {
    pub field: FieldId,
    pub value: Cell,
    pub rows: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HiddenGroup {
    pub field: FieldId,
    pub value: Cell,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmptyGroups {
    pub field: FieldId,
    pub shown: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabSetup {
    pub name: String,
    pub layout: Layout,
    pub group: Option<FieldId>,
    pub group_unit: GroupUnit,
    pub date: Option<FieldId>,
    pub week: bool,
    pub cards: Option<Vec<FieldId>>,
    pub sorts: Vec<Sort>,
    pub filters: Vec<Filter>,
    pub folded: Vec<Cell>,
    pub totals: Vec<crate::FieldTotal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_group: Option<FieldId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sub_folded: Vec<Cell>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limits: Vec<GroupLimit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub empty_groups: Vec<EmptyGroups>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<HiddenGroup>,
}

impl TabSetup {
    pub fn of(layout: Layout) -> Self {
        let name = match layout {
            Layout::Table => "Table",
            Layout::Board => "Board",
            Layout::Calendar => "Calendar",
        };
        Self {
            name: name.to_string(),
            layout,
            group: None,
            group_unit: GroupUnit::default(),
            date: None,
            week: false,
            cards: None,
            sorts: Vec::new(),
            filters: Vec::new(),
            folded: Vec::new(),
            totals: Vec::new(),
            sub_group: None,
            sub_folded: Vec::new(),
            limits: Vec::new(),
            empty_groups: Vec::new(),
            hidden: Vec::new(),
        }
    }

    pub fn shows_empty_groups(&self, field: &FieldId) -> Option<bool> {
        let mut chosen = self.empty_groups.iter();
        let known = chosen.find(|known| known.field == *field);
        known.map(|known| known.shown)
    }

    pub(crate) fn limit(&self, field: &FieldId, value: &Cell) -> Option<u32> {
        let mut limits = self.limits.iter();
        let known = limits.find(|known| known.field == *field && known.value == *value);
        known.map(|known| known.rows)
    }
}

fn group_key(kind: &str, field: &FieldId, value: &Cell) -> Result<String, Error> {
    Ok(format!("{kind}{field}/{}", encode(value)?))
}

fn stored_group(kind: &str, key: &str) -> Option<(FieldId, Cell)> {
    let (field, value) = key.strip_prefix(kind)?.split_once('/')?;
    Some((FieldId::stored(field), stored(Some(value))?))
}

pub(crate) fn copied(key: String, names: &Names) -> String {
    let kinds = [LIMIT, HIDDEN, EMPTY_GROUPS, FOLDED, SUB_FOLDED];
    if kinds.iter().any(|kind| key.starts_with(kind)) {
        names.within(&key)
    } else {
        key
    }
}

fn stored_folds(entry: &model::Entry, kind: &str) -> Vec<Cell> {
    let folded = entry.fields().filter(|(_, folded)| *folded == "true");
    folded
        .filter_map(|(key, _)| stored(Some(key.strip_prefix(kind)?)))
        .collect()
}

fn stored_limit((key, rows): (&str, &str)) -> Option<GroupLimit> {
    let (field, value) = stored_group(LIMIT, key)?;
    let rows = rows.parse().ok()?;
    Some(GroupLimit { field, value, rows })
}

fn stored_hidden((key, _): (&str, &str)) -> Option<HiddenGroup> {
    let (field, value) = stored_group(HIDDEN, key)?;
    Some(HiddenGroup { field, value })
}

fn stored_empty((key, shown): (&str, &str)) -> Option<EmptyGroups> {
    Some(EmptyGroups {
        field: FieldId::stored(key.strip_prefix(EMPTY_GROUPS)?),
        shown: stored(Some(shown))?,
    })
}

pub trait Keyed: Clone + PartialEq {
    type Key: Clone + Eq + Hash;

    fn key(&self) -> Self::Key;
}

macro_rules! keyed {
    ($($item:ty: $key:ty = |$it:ident| $of:expr;)*) => {
        $(impl Keyed for $item {
            type Key = $key;

            fn key(&self) -> $key {
                let $it = self;
                $of
            }
        })*
    };
}

keyed! {
    Cell: Cell = |value| value.clone();
    crate::FieldTotal: FieldId = |total| total.field.clone();
    EmptyGroups: FieldId = |chosen| chosen.field.clone();
    GroupLimit: (FieldId, Cell) = |limit| (limit.field.clone(), limit.value.clone());
    HiddenGroup: (FieldId, Cell) = |group| (group.field.clone(), group.value.clone());
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    default,
    bound(
        serialize = "T: Serialize, T::Key: Serialize",
        deserialize = "T: Deserialize<'de>, T::Key: Deserialize<'de>"
    )
)]
pub struct ItemsChange<T: Keyed> {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub set: Vec<T>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<T::Key>,
}

impl<T: Keyed> Default for ItemsChange<T> {
    fn default() -> Self {
        Self {
            set: Vec::new(),
            gone: Vec::new(),
        }
    }
}

impl<T: Keyed> ItemsChange<T> {
    fn is_empty(&self) -> bool {
        self.set.is_empty() && self.gone.is_empty()
    }

    fn between(was: &[T], now: &[T]) -> Self {
        let (was, now) = (unlike(was, now), unlike(now, was));
        let by_key = |items: &[T]| -> HashMap<T::Key, T> {
            let items = items.iter();
            items.map(|item| (item.key(), item.clone())).collect()
        };
        let (had, has) = (by_key(was), by_key(now));
        let set = now.iter().filter(|item| had.get(&item.key()) != Some(item));
        let gone = was.iter().map(T::key).filter(|key| !has.contains_key(key));
        Self {
            set: set.cloned().collect(),
            gone: gone.collect(),
        }
    }

    fn onto(self, items: &mut Vec<T>) {
        let mut replaced: HashSet<T::Key> = self.set.iter().map(T::key).collect();
        replaced.extend(self.gone);
        items.retain(|item| !replaced.contains(&item.key()));
        items.extend(self.set);
    }
}

fn unlike<'a, T: PartialEq>(items: &'a [T], other: &[T]) -> &'a [T] {
    let same = |(one, two): &(&T, &T)| one == two;
    let start = items.iter().zip(other).take_while(same).count();
    let (items, other) = (&items[start..], &other[start..]);
    let ends = items.iter().rev().zip(other.iter().rev());
    &items[..items.len() - ends.take_while(same).count()]
}

macro_rules! tab_change {
    (whole { $($part:ident: $kind:ty,)* } items { $($items:ident: $item:ty,)* }) => {
        #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct TabChange {
            $(#[serde(skip_serializing_if = "Option::is_none", deserialize_with = "given")]
            pub $part: Option<$kind>,)*
            $(#[serde(skip_serializing_if = "ItemsChange::is_empty")]
            pub $items: ItemsChange<$item>,)*
        }

        impl TabChange {
            pub fn between(was: &TabSetup, now: &TabSetup) -> Self {
                Self {
                    $($part: (was.$part != now.$part).then(|| now.$part.clone()),)*
                    $($items: ItemsChange::between(&was.$items, &now.$items),)*
                }
            }

            pub(crate) fn onto(self, setup: &mut TabSetup) {
                $(if let Some(part) = self.$part {
                    setup.$part = part;
                })*
                $(self.$items.onto(&mut setup.$items);)*
            }
        }
    };
}

tab_change! {
    whole {
        name: String,
        layout: Layout,
        group: Option<FieldId>,
        group_unit: GroupUnit,
        date: Option<FieldId>,
        week: bool,
        cards: Option<Vec<FieldId>>,
        sorts: Vec<Sort>,
        filters: Vec<Filter>,
        sub_group: Option<FieldId>,
    }
    items {
        folded: Cell,
        totals: crate::FieldTotal,
        sub_folded: Cell,
        limits: GroupLimit,
        empty_groups: EmptyGroups,
        hidden: HiddenGroup,
    }
}

fn given<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    from: D,
) -> Result<Option<T>, D::Error> {
    Deserialize::deserialize(from).map(Some)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    pub setup: TabSetup,
}

pub(crate) fn read(doc: &AutoCommit, view: &ObjId, id: &str) -> Vec<Tab> {
    let tabs: Vec<Tab> = model::child(doc, view, TABS).map_or_else(Vec::new, |tabs| {
        model::sorted_in(doc, &tabs)
            .into_iter()
            .map(|entry| Tab {
                id: TabId::stored(&entry.id),
                setup: TabSetup {
                    name: entry.get(NAME).unwrap_or_default().to_string(),
                    layout: Layout::of(entry.get(LAYOUT)),
                    group: entry.get(GROUP).map(FieldId::stored),
                    group_unit: stored(entry.get(GROUP_UNIT)).unwrap_or_default(),
                    cards: stored(entry.get(CARDS)),
                    date: entry.get(DATE).map(FieldId::stored),
                    week: entry.get(WEEK) == Some("true"),
                    sorts: stored(entry.get(ROW_SORT)).unwrap_or_default(),
                    filters: stored(entry.get(ROW_FILTER)).unwrap_or_default(),
                    folded: stored_folds(&entry, FOLDED),
                    totals: stored(entry.get(TOTALS)).unwrap_or_default(),
                    sub_group: entry.get(SUB_GROUP).map(FieldId::stored),
                    sub_folded: stored_folds(&entry, SUB_FOLDED),
                    limits: entry.fields().filter_map(stored_limit).collect(),
                    empty_groups: entry.fields().filter_map(stored_empty).collect(),
                    hidden: entry.fields().filter_map(stored_hidden).collect(),
                },
            })
            .collect()
    });
    if tabs.is_empty() {
        vec![Tab {
            id: TabId::stored(id),
            setup: TabSetup::of(Layout::Table),
        }]
    } else {
        tabs
    }
}

pub(crate) fn begin(doc: &mut AutoCommit, view: &ObjId) -> Result<ObjId, Error> {
    match model::child(doc, view, TABS) {
        Some(tabs) => Ok(tabs),
        None => Ok(doc.put_object(view, TABS, ObjType::Map)?),
    }
}

pub(crate) fn start(
    doc: &mut AutoCommit,
    view: &ObjId,
    id: &str,
    setup: &TabSetup,
) -> Result<(), Error> {
    let tabs = begin(doc, view)?;
    let sort = crate::sort_key::between(None, None)?;
    let entry = model::insert_in(doc, &tabs, id, &[(SORT, &sort)])?;
    write(doc, &entry, None, setup)
}

pub(crate) fn inherit(doc: &mut AutoCommit, entry: &ObjId, tabs: &[Tab]) -> Result<(), Error> {
    let map = begin(doc, entry)?;
    for old in model::sorted_in(doc, &map) {
        let held = model::live_in(doc, &map, &old.id).ok_or(Error::NotFound)?;
        model::mark_deleted(doc, &held)?;
    }
    let mut previous = None;
    for tab in tabs {
        let sort = crate::sort_key::between(previous.as_deref(), None)?;
        let held = model::insert_in(doc, &map, tab.id.as_str(), &[(SORT, &sort)])?;
        write(doc, &held, None, &tab.setup)?;
        previous = Some(sort);
    }
    Ok(())
}

pub(crate) fn keep(doc: &mut AutoCommit, view: &ObjId, id: &str) -> Result<(), Error> {
    if model::child(doc, view, TABS).is_some_and(|tabs| !model::sorted_in(doc, &tabs).is_empty()) {
        return Ok(());
    }
    start(doc, view, id, &TabSetup::of(Layout::Table))
}

fn stored<T: serde::de::DeserializeOwned>(json: Option<&str>) -> Option<T> {
    serde_json::from_str(json?).ok()
}

pub(crate) fn live(database: &Database, setup: &TabSetup) -> TabSetup {
    let gone =
        |checked: Result<(), Error>| matches!(checked, Err(Error::NotFound | Error::WrongKind));
    let field = |field: &FieldId| database.field(field).map(|_| ());
    let group = setup.group.clone().filter(|group| !gone(field(group)));
    let sub_group = setup.sub_group.clone();
    let sub_group = sub_group.filter(|sub| !gone(field(sub)) && Some(sub) != group.as_ref());
    let stands = |field: &FieldId, value: &Cell| {
        database.field(field).is_ok_and(|field| match value {
            Cell::Select(value) => field.options.iter().any(|known| known.id == *value),
            _ => true,
        })
    };
    let limits = setup.limits.iter();
    let limits = limits.filter(|limit| stands(&limit.field, &limit.value));
    let hidden = setup.hidden.iter();
    let hidden = hidden.filter(|group| stands(&group.field, &group.value));
    let empty_groups = setup.empty_groups.iter();
    let empty_groups = empty_groups.filter(|chosen| !gone(field(&chosen.field)));
    TabSetup {
        empty_groups: empty_groups.cloned().collect(),
        folded: if group.is_some() {
            setup.folded.clone()
        } else {
            Vec::new()
        },
        group,
        sub_folded: if sub_group.is_some() {
            setup.sub_folded.clone()
        } else {
            Vec::new()
        },
        sub_group,
        limits: limits.cloned().collect(),
        hidden: hidden.cloned().collect(),
        date: setup.date.clone().filter(|date| !gone(field(date))),
        week: setup.week,
        cards: setup.cards.as_ref().map(|cards| {
            cards
                .iter()
                .filter(|card| !gone(field(card)))
                .cloned()
                .collect()
        }),
        sorts: setup
            .sorts
            .iter()
            .filter(|sort| !gone(crate::database_query::check_sort(database, sort)))
            .cloned()
            .collect(),
        filters: setup
            .filters
            .iter()
            .map(|filter| crate::database_query::trimmed(database, filter))
            .filter(|filter| !gone(crate::database_query::check_filter(database, filter)))
            .collect(),
        totals: setup
            .totals
            .iter()
            .filter(|total| !gone(field(&total.field)))
            .cloned()
            .collect(),
        ..setup.clone()
    }
}

pub(crate) fn board_group<'a>(database: &'a Database, setup: &TabSetup) -> Option<&'a Field> {
    let chosen = |field: &&Field| Some(&field.id) == setup.group.as_ref();
    let first = |field: &&Field| field.kind == FieldKind::Select && field.id != table_column();
    let mut fields = database.fields.iter();
    let chosen = fields.find(chosen);
    chosen.or_else(|| database.fields.iter().find(first))
}

pub(crate) fn check(
    database: &Database,
    before: Option<&TabSetup>,
    after: &TabSetup,
) -> Result<(), Error> {
    let kept = |same: fn(&TabSetup, &TabSetup) -> bool| before.is_some_and(|b| same(b, after));
    let kind = |field: &FieldId| database.field(field).map(|field| field.kind);
    let groups = |group: &FieldId| {
        Ok::<_, Error>(matches!(
            kind(group)?.value_kind(),
            FieldKind::Select
                | FieldKind::Checkbox
                | FieldKind::Text
                | FieldKind::Number
                | FieldKind::Date
                | FieldKind::Link
        ))
    };
    if let Some(group) = &after.group
        && !kept(|a, b| a.group == b.group)
        && !groups(group)?
    {
        return Err(Error::WrongKind);
    }
    if let Some(sub) = &after.sub_group
        && !kept(|a, b| (&a.sub_group, &a.group) == (&b.sub_group, &b.group))
        && (after.group.as_ref() == Some(sub) || !groups(sub)?)
    {
        return Err(Error::WrongKind);
    }
    if let Some(date) = &after.date
        && !kept(|a, b| a.date == b.date)
        && kind(date)? != FieldKind::Date
    {
        return Err(Error::WrongKind);
    }
    if !kept(|a, b| a.sorts == b.sorts) {
        if after.sorts.len() > crate::MAX_FIELDS {
            return Err(Error::TooMany);
        }
        for sort in &after.sorts {
            crate::database_query::check_sort(database, sort)?;
        }
    }
    if !kept(|a, b| a.filters == b.filters) {
        if after.filters.len() > crate::MAX_FIELDS {
            return Err(Error::TooMany);
        }
        for filter in &after.filters {
            crate::database_query::check_filter(database, filter)?;
        }
    }
    if let Some(cards) = &after.cards
        && !kept(|a, b| a.cards == b.cards)
    {
        if cards.len() > crate::MAX_FIELDS {
            return Err(Error::TooMany);
        }
        for card in cards {
            kind(card)?;
        }
    }
    if !kept(|a, b| a.totals == b.totals) {
        if after.totals.len() > crate::MAX_FIELDS {
            return Err(Error::TooMany);
        }
        for total in &after.totals {
            let numbers = matches!(kind(&total.field)?, FieldKind::Number | FieldKind::Formula);
            if total.total.numeric() && !numbers {
                return Err(Error::WrongKind);
            }
            if let crate::Total::Formula(formula) = &total.total {
                crate::calculation::check_formula(formula)?;
            }
        }
    }
    if !kept(|a, b| a.folded == b.folded) {
        check_values(before.map_or(0, |b| b.folded.len()), after.folded.iter())?;
    }
    if !kept(|a, b| a.sub_folded == b.sub_folded) {
        check_values(
            before.map_or(0, |b| b.sub_folded.len()),
            after.sub_folded.iter(),
        )?;
    }
    if !kept(|a, b| a.hidden == b.hidden) {
        let hidden = after.hidden.iter().map(|group| &group.value);
        check_values(before.map_or(0, |b| b.hidden.len()), hidden)?;
    }
    for chosen in &after.empty_groups {
        let known = before.is_some_and(|before| before.empty_groups.contains(chosen));
        if !known && !groups(&chosen.field)? {
            return Err(Error::WrongKind);
        }
    }
    if !kept(|a, b| a.limits == b.limits) {
        let limits = after.limits.iter().map(|limit| &limit.value);
        check_values(before.map_or(0, |b| b.limits.len()), limits)?;
        for limit in &after.limits {
            if !(1..=MAX_LIMIT).contains(&limit.rows) {
                return Err(Error::OutOfRange);
            }
        }
    }
    Ok(())
}

fn check_values<'a>(
    before: usize,
    values: impl ExactSizeIterator<Item = &'a Cell>,
) -> Result<(), Error> {
    if values.len() > before.max(MAX_OPTIONS + 1) {
        return Err(Error::TooMany);
    }
    for value in values {
        match value {
            Cell::Empty
            | Cell::Select(_)
            | Cell::Checkbox(_)
            | Cell::Text(_)
            | Cell::Number(_)
            | Cell::Date(_) => {}
            Cell::Links(rows) if rows.len() == 1 => {}
            _ => return Err(Error::WrongKind),
        }
    }
    Ok(())
}

pub(crate) fn add(
    doc: &mut AutoCommit,
    view: &ObjId,
    place: Place<&TabId>,
    setup: &TabSetup,
) -> Result<TabId, Error> {
    let tabs = model::child(doc, view, TABS).ok_or(Error::NotFound)?;
    let siblings = Siblings::read(doc, &tabs, |_| true);
    if siblings.living.len() >= MAX_TABS {
        return Err(Error::TooMany);
    }
    let sort = siblings.key(place.map(|tab| tab.as_str()))?;
    let tab = TabId::new()?;
    let entry = model::insert_in(doc, &tabs, tab.as_str(), &[(SORT, &sort)])?;
    write(doc, &entry, None, setup)?;
    Ok(tab)
}

pub(crate) fn set(
    doc: &mut AutoCommit,
    view: &ObjId,
    tab: &TabId,
    before: &TabSetup,
    after: &TabSetup,
) -> Result<(), Error> {
    write(doc, &entry(doc, view, tab)?, Some(before), after)
}

pub(crate) fn move_after(
    doc: &mut AutoCommit,
    view: &ObjId,
    tab: &TabId,
    after: Option<&TabId>,
) -> Result<(), Error> {
    let entry = entry(doc, view, tab)?;
    let tabs = model::child(doc, view, TABS).ok_or(Error::NotFound)?;
    let siblings = Siblings::read(doc, &tabs, |sibling| sibling.id != tab.as_str());
    let place = after.map_or(Place::First, Place::After);
    let sort = siblings.key(place.map(TabId::as_str))?;
    Ok(doc.put(&entry, SORT, sort)?)
}

pub(crate) fn remove(doc: &mut AutoCommit, view: &ObjId, tab: &TabId) -> Result<(), Error> {
    let entry = entry(doc, view, tab)?;
    if model::child(doc, view, TABS).map_or(0, |tabs| model::sorted_in(doc, &tabs).len()) <= 1 {
        return Err(Error::NotAllowed);
    }
    model::mark_deleted(doc, &entry)
}

fn entry(doc: &AutoCommit, view: &ObjId, tab: &TabId) -> Result<ObjId, Error> {
    let tabs = model::child(doc, view, TABS).ok_or(Error::NotFound)?;
    model::live_in(doc, &tabs, tab.as_str()).ok_or(Error::NotFound)
}

fn write(
    doc: &mut AutoCommit,
    entry: &ObjId,
    before: Option<&TabSetup>,
    after: &TabSetup,
) -> Result<(), Error> {
    let nothing = TabSetup::of(after.layout);
    let was = before.map(|before| entries(before, after)).transpose()?;
    let was = was.unwrap_or_default();
    let now = entries(after, before.unwrap_or(&nothing))?;
    for key in was.keys().filter(|key| !now.contains_key(*key)) {
        if doc.get(entry, key.as_str())?.is_some() {
            doc.delete(entry, key.as_str())?;
        }
    }
    for (key, value) in now {
        if was.get(&key) != Some(&value) {
            doc.put(entry, key, value)?;
        }
    }
    Ok(())
}

fn entries(setup: &TabSetup, other: &TabSetup) -> Result<BTreeMap<String, String>, Error> {
    let id = |field: &FieldId| field.as_str().to_string();
    let week = setup.week.then(|| "true".to_string());
    let unit = (setup.group_unit != GroupUnit::default()).then_some(&setup.group_unit);
    let single = [
        (NAME, Some(setup.name.clone())),
        (LAYOUT, Some(setup.layout.key().to_string())),
        (GROUP, setup.group.as_ref().map(id)),
        (GROUP_UNIT, unit.map(encode).transpose()?),
        (DATE, setup.date.as_ref().map(id)),
        (WEEK, week),
        (CARDS, setup.cards.as_ref().map(encode).transpose()?),
        (ROW_SORT, encoded(&setup.sorts)?),
        (ROW_FILTER, encoded(&setup.filters)?),
        (TOTALS, encoded(&setup.totals)?),
        (SUB_GROUP, setup.sub_group.as_ref().map(id)),
    ];
    let single = single.into_iter();
    let mut entries: BTreeMap<String, String> = single
        .filter_map(|(key, value)| Some((key.to_string(), value?)))
        .collect();
    for limit in unlike(&setup.limits, &other.limits) {
        let key = group_key(LIMIT, &limit.field, &limit.value)?;
        entries.insert(key, limit.rows.to_string());
    }
    for group in unlike(&setup.hidden, &other.hidden) {
        let key = group_key(HIDDEN, &group.field, &group.value)?;
        entries.insert(key, "true".to_string());
    }
    for chosen in unlike(&setup.empty_groups, &other.empty_groups) {
        let key = format!("{EMPTY_GROUPS}{}", chosen.field);
        entries.insert(key, chosen.shown.to_string());
    }
    let folded = unlike(&setup.folded, &other.folded);
    let sub_folded = unlike(&setup.sub_folded, &other.sub_folded);
    for (kind, folds) in [(FOLDED, folded), (SUB_FOLDED, sub_folded)] {
        for value in folds {
            entries.insert(format!("{kind}{}", encode(value)?), "true".to_string());
        }
    }
    Ok(entries)
}

fn encoded<T: Serialize>(items: &[T]) -> Result<Option<String>, Error> {
    (!items.is_empty()).then(|| encode(&items)).transpose()
}

fn encode<T: Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| Error::WrongKind)
}
