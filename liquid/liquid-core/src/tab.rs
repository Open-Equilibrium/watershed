use std::collections::{BTreeMap, BTreeSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ReadDoc};
use serde::{Deserialize, Serialize};

use crate::joined::table_column;
use crate::model::{self, NAME, ROW_FILTER, ROW_SORT, SORT, Siblings};
use crate::template::Names;
use crate::{
    Cell, Database, Error, Field, FieldId, FieldKind, FieldUse, Filter, GroupUnit, MAX_OPTIONS,
    Mutation, Place, Sort, TabId,
};

pub const MAX_TABS: usize = 50;

pub(crate) const TABS: &str = "tabs";
const LAYOUT: &str = "layout";
const GROUP: &str = "group";
const DATE: &str = "date";
const GROUP_UNIT: &str = "group-unit";
const CARDS: &str = "cards";
const WEEK: &str = "week";
const FOLDED: &str = "folded";
const TOTALS: &str = "totals";
const SUB_GROUP: &str = "sub-group";
const SUB_FOLDED: &str = "sub-folded";
const LIMIT: &str = "limit/";
const HIDDEN: &str = "hidden/";
const FOLDED_EACH: &str = "folded/";
const SUB_FOLDED_EACH: &str = "sub-folded/";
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
    #[serde(default)]
    pub week: bool,
    pub cards: Option<Vec<FieldId>>,
    pub sorts: Vec<Sort>,
    pub filters: Vec<Filter>,
    pub folded: Vec<Cell>,
    #[serde(default)]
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

    pub fn edit(&mut self, edit: &Mutation) -> Result<(), Error> {
        match edit {
            Mutation::RenameTab { name, .. } => self.name.clone_from(name),
            Mutation::SetTabLayout { layout, .. } => self.layout = *layout,
            Mutation::SetTabGroup { group, .. } => self.set_group(group.as_ref()),
            Mutation::SetTabGroupUnit { unit, .. } => self.group_unit = *unit,
            Mutation::SetTabWeek { week, .. } => self.week = *week,
            Mutation::SetTabCards { cards, .. } => self.cards.clone_from(cards),
            Mutation::SetTabDate { date, .. } => self.date.clone_from(date),
            Mutation::SetTabSort { sorts, .. } => self.sorts.clone_from(sorts),
            Mutation::SetTabFilter { filters, .. } => self.filters.clone_from(filters),
            Mutation::SetTabTotal { field, total, .. } => {
                self.totals.retain(|kept| kept.field != *field);
                self.totals
                    .extend(total.as_ref().map(|total| crate::FieldTotal {
                        field: field.clone(),
                        total: total.clone(),
                    }));
            }
            Mutation::SetTabFolded { folded, .. } => self.folded.clone_from(folded),
            Mutation::SetTabSubGroup { group, .. } => self.sub_group.clone_from(group),
            Mutation::SetTabSubFolded { folded, .. } => self.sub_folded.clone_from(folded),
            Mutation::SetTabLimit {
                field, value, rows, ..
            } => self.set_limit(field, value, *rows),
            Mutation::SetTabEmptyGroups { field, shown, .. } => {
                self.set_empty_groups(field, *shown);
            }
            Mutation::SetTabHidden {
                field,
                value,
                hidden,
                ..
            } => self.set_hidden(field, value, *hidden),
            _ => return Err(Error::WrongKind),
        }
        Ok(())
    }

    fn set_group(&mut self, group: Option<&FieldId>) {
        self.group = group.cloned();
        if self.sub_group == self.group {
            self.sub_group = None;
        }
    }

    fn set_limit(&mut self, field: &FieldId, value: &Cell, rows: Option<u32>) {
        self.limits
            .retain(|known| known.field != *field || known.value != *value);
        self.limits.extend(rows.map(|rows| GroupLimit {
            field: field.clone(),
            value: value.clone(),
            rows,
        }));
    }

    fn set_empty_groups(&mut self, field: &FieldId, shown: bool) {
        self.empty_groups.retain(|known| known.field != *field);
        self.empty_groups.push(EmptyGroups {
            field: field.clone(),
            shown,
        });
        self.empty_groups.sort_by(|a, b| a.field.cmp(&b.field));
    }

    pub fn shows_empty_groups(&self, field: &FieldId) -> Option<bool> {
        let mut chosen = self.empty_groups.iter();
        let known = chosen.find(|known| known.field == *field);
        known.map(|known| known.shown)
    }

    fn set_hidden(&mut self, field: &FieldId, value: &Cell, hidden: bool) {
        let group = HiddenGroup {
            field: field.clone(),
            value: value.clone(),
        };
        self.hidden.retain(|known| *known != group);
        if hidden {
            self.hidden.push(group);
        } else {
            self.folded.retain(|known| known != value);
        }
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
    let kinds = [LIMIT, HIDDEN, EMPTY_GROUPS, FOLDED_EACH, SUB_FOLDED_EACH];
    if kinds.iter().any(|kind| key.starts_with(kind)) {
        names.within(&key)
    } else {
        key
    }
}

fn stored_folds(entry: &model::Entry, list: &str, each: &str) -> Vec<Cell> {
    let mut folds: Vec<Cell> = stored(entry.get(list)).unwrap_or_default();
    for (key, folded) in entry.fields() {
        if let Some(value) = key.strip_prefix(each).and_then(|value| stored(Some(value))) {
            folds.retain(|known| *known != value);
            if folded == "true" {
                folds.push(value);
            }
        }
    }
    folds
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "given")]
    pub group: Option<Option<FieldId>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "given")]
    pub date: Option<Option<FieldId>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sorts: Option<Vec<Sort>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filters: Option<Vec<Filter>>,
}

fn given<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Option<FieldId>>, D::Error> {
    Deserialize::deserialize(from).map(Some)
}

impl TabChange {
    pub(crate) fn onto(&self, setup: &mut TabSetup) {
        let Self {
            name,
            layout,
            group,
            date,
            sorts,
            filters,
        } = self.clone();
        setup.name = name.unwrap_or_else(|| std::mem::take(&mut setup.name));
        setup.layout = layout.unwrap_or(setup.layout);
        if let Some(group) = group.filter(|group| *group != setup.group) {
            setup.group = group;
            setup.folded.clear();
        }
        setup.date = date.unwrap_or_else(|| setup.date.take());
        setup.sorts = sorts.unwrap_or_else(|| std::mem::take(&mut setup.sorts));
        setup.filters = filters.unwrap_or_else(|| std::mem::take(&mut setup.filters));
    }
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
                    sorts: stored_list(entry.get(ROW_SORT)),
                    filters: stored_list(entry.get(ROW_FILTER)),
                    folded: stored_folds(&entry, FOLDED, FOLDED_EACH),
                    totals: stored(entry.get(TOTALS)).unwrap_or_default(),
                    sub_group: entry.get(SUB_GROUP).map(FieldId::stored),
                    sub_folded: stored_folds(&entry, SUB_FOLDED, SUB_FOLDED_EACH),
                    limits: entry.fields().filter_map(stored_limit).collect(),
                    empty_groups: entry.fields().filter_map(stored_empty).collect(),
                    hidden: entry.fields().filter_map(stored_hidden).collect(),
                },
            })
            .collect()
    });
    if tabs.is_empty() {
        vec![stored_before_tabs(doc, view, id)]
    } else {
        tabs
    }
}

fn stored_before_tabs(doc: &AutoCommit, view: &ObjId, id: &str) -> Tab {
    let key = |key| model::string(doc, view, key);
    Tab {
        id: TabId::stored(id),
        setup: TabSetup {
            sorts: stored_list(key(ROW_SORT).as_deref()),
            filters: stored_list(key(ROW_FILTER).as_deref()),
            ..TabSetup::of(Layout::Table)
        },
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

pub(crate) fn keep(doc: &mut AutoCommit, view: &ObjId, id: &str) -> Result<(), Error> {
    if model::child(doc, view, TABS).is_some_and(|tabs| !model::sorted_in(doc, &tabs).is_empty()) {
        return Ok(());
    }
    let tab = stored_before_tabs(doc, view, id);
    start(doc, view, id, &tab.setup)?;
    for key in [ROW_SORT, ROW_FILTER] {
        if doc.get(view, key)?.is_some() {
            doc.delete(view, key)?;
        }
    }
    Ok(())
}

fn stored<T: serde::de::DeserializeOwned>(json: Option<&str>) -> Option<T> {
    serde_json::from_str(json?).ok()
}

fn stored_list<T: serde::de::DeserializeOwned>(json: Option<&str>) -> Vec<T> {
    let Some(json) = json else {
        return Vec::new();
    };
    serde_json::from_str(json)
        .or_else(|_| serde_json::from_str(json).map(|one| vec![one]))
        .unwrap_or_default()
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
    let groups = |group: &FieldId| Ok::<_, Error>(kind(group)?.serves(FieldUse::Group));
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
            let numbers = kind(&total.field)?.serves(FieldUse::Sum);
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
    let was = before.map(values).transpose()?;
    for (at, (key, value)) in values(after)?.into_iter().enumerate() {
        if was.as_ref().is_some_and(|was| was[at].1 == value) {
            continue;
        }
        match value {
            Some(value) => doc.put(entry, key, value)?,
            None if doc.get(entry, key)?.is_some() => doc.delete(entry, key)?,
            None => {}
        }
    }
    let nothing = TabSetup::of(after.layout);
    let before = before.unwrap_or(&nothing);
    if (&before.limits, &before.hidden, &before.empty_groups)
        != (&after.limits, &after.hidden, &after.empty_groups)
    {
        let (was, now) = (group_entries(before)?, group_entries(after)?);
        for key in was.keys().filter(|key| !now.contains_key(*key)) {
            doc.delete(entry, key.as_str())?;
        }
        for (key, value) in now
            .iter()
            .filter(|(key, value)| was.get(*key) != Some(value))
        {
            doc.put(entry, key.as_str(), value.as_str())?;
        }
    }
    write_folds(
        doc,
        entry,
        (FOLDED, FOLDED_EACH),
        [&before.folded, &after.folded],
    )?;
    let sub_folded = [&before.sub_folded, &after.sub_folded];
    write_folds(doc, entry, (SUB_FOLDED, SUB_FOLDED_EACH), sub_folded)
}

fn group_entries(setup: &TabSetup) -> Result<BTreeMap<String, String>, Error> {
    let limits = setup.limits.iter().map(|limit| {
        let key = group_key(LIMIT, &limit.field, &limit.value)?;
        Ok((key, limit.rows.to_string()))
    });
    let hidden = setup.hidden.iter().map(|group| {
        let key = group_key(HIDDEN, &group.field, &group.value)?;
        Ok((key, "true".to_string()))
    });
    let empty = setup.empty_groups.iter().map(|chosen| {
        let key = format!("{EMPTY_GROUPS}{}", chosen.field);
        Ok((key, chosen.shown.to_string()))
    });
    limits.chain(hidden).chain(empty).collect()
}

fn write_folds(
    doc: &mut AutoCommit,
    entry: &ObjId,
    (list, each): (&str, &str),
    [was, now]: [&Vec<Cell>; 2],
) -> Result<(), Error> {
    if was == now {
        return Ok(());
    }
    let keys = |folds: &[Cell]| folds.iter().map(encode).collect::<Result<BTreeSet<_>, _>>();
    let listed: Vec<Cell> = stored(model::string(doc, entry, list).as_deref()).unwrap_or_default();
    let (listed, was, now) = (keys(&listed)?, keys(was)?, keys(now)?);
    for value in was.symmetric_difference(&now) {
        let key = format!("{each}{value}");
        let folded = now.contains(value);
        if folded != listed.contains(value) {
            doc.put(entry, key, folded.to_string())?;
        } else if doc.get(entry, key.as_str())?.is_some() {
            doc.delete(entry, key)?;
        }
    }
    Ok(())
}

fn values(setup: &TabSetup) -> Result<[(&'static str, Option<String>); 11], Error> {
    let id = |field: &Option<FieldId>| field.as_ref().map(|field| field.as_str().to_string());
    Ok([
        (NAME, Some(setup.name.clone())),
        (LAYOUT, Some(setup.layout.key().to_string())),
        (GROUP, id(&setup.group)),
        (
            GROUP_UNIT,
            (setup.group_unit != GroupUnit::default())
                .then(|| encode(&setup.group_unit))
                .transpose()?,
        ),
        (DATE, id(&setup.date)),
        (WEEK, setup.week.then(|| "true".to_string())),
        (CARDS, setup.cards.as_ref().map(encode).transpose()?),
        (
            ROW_SORT,
            (!setup.sorts.is_empty())
                .then(|| encode(&setup.sorts))
                .transpose()?,
        ),
        (
            ROW_FILTER,
            (!setup.filters.is_empty())
                .then(|| encode(&setup.filters))
                .transpose()?,
        ),
        (
            TOTALS,
            (!setup.totals.is_empty())
                .then(|| encode(&setup.totals))
                .transpose()?,
        ),
        (SUB_GROUP, id(&setup.sub_group)),
    ])
}

fn encode<T: Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| Error::WrongKind)
}

#[cfg(test)]
mod tests {
    use automerge::transaction::Transactable;
    use automerge::{ActorId, AutoCommit, ReadDoc};

    use super::{Layout, TabSetup};
    use crate::model::{self, ROW_FILTER, ROW_SORT, TABLE, VIEWS};
    use crate::{Cell, FieldId, Filter, Match, OptionId, Sort, TabId};

    #[test]
    fn a_view_stored_before_tabs_reads_as_one_table_tab_and_keeps_it_on_write() {
        let mut doc = crate::root_map::document(crate::root_map::PAGE, &ActorId::random());
        let sort = Sort {
            field: FieldId::stored("f"),
            descending: true,
        };
        let filter = Filter {
            field: FieldId::stored("f"),
            matches: Match::NotEmpty,
        };
        let (sorted, filtered) = (
            serde_json::to_string(&sort).unwrap(),
            serde_json::to_string(&filter).unwrap(),
        );
        let view = model::insert(
            &mut doc,
            VIEWS,
            "v",
            &[(TABLE, "t"), (ROW_SORT, &sorted), (ROW_FILTER, &filtered)],
        )
        .unwrap();
        let read = super::read(&doc, &view, "v");
        let legacy = TabSetup {
            sorts: vec![sort.clone()],
            filters: vec![filter],
            ..TabSetup::of(Layout::Table)
        };
        assert_eq!(read.len(), 1);
        assert_eq!(
            (&read[0].id, &read[0].setup),
            (&TabId::stored("v"), &legacy)
        );

        super::keep(&mut doc, &view, "v").unwrap();
        let renamed = TabSetup {
            name: "All".into(),
            ..legacy.clone()
        };
        super::set(&mut doc, &view, &TabId::stored("v"), &legacy, &renamed).unwrap();
        let kept = super::read(&doc, &view, "v");
        assert_eq!((kept.len(), &kept[0].setup), (1, &renamed));
        assert!(doc.get(&view, ROW_SORT).unwrap().is_none());
    }

    #[test]
    fn two_devices_show_two_columns_of_a_list_stored_before() {
        let mut doc = crate::root_map::document(crate::root_map::PAGE, &ActorId::random());
        let view = model::insert(&mut doc, VIEWS, "v", &[(TABLE, "t")]).unwrap();
        super::keep(&mut doc, &view, "v").unwrap();
        let tab = TabId::stored("v");
        let columns = ["a", "b", "c"].map(|id| Cell::Select(OptionId::stored(id)));
        let entry = super::entry(&doc, &view, &tab).unwrap();
        let list = serde_json::to_string(&columns[..2]).unwrap();
        doc.put(&entry, "folded", list).unwrap();
        let folded = |doc: &AutoCommit| super::read(doc, &view, "v")[0].setup.folded.clone();
        assert_eq!(folded(&doc), columns[..2]);
        let set = |doc: &mut AutoCommit, shown: &[Cell]| {
            let before = super::read(doc, &view, "v")[0].setup.clone();
            let after = TabSetup {
                folded: shown.to_vec(),
                ..before.clone()
            };
            super::set(doc, &view, &tab, &before, &after).unwrap();
        };
        let mut other = doc.fork();
        set(&mut doc, &columns[1..]);
        set(&mut other, &columns[..1]);
        doc.merge(&mut other).unwrap();
        assert_eq!(folded(&doc), columns[2..]);
        set(&mut doc, &columns[..1]);
        assert_eq!(folded(&doc), columns[..1]);
    }
}
