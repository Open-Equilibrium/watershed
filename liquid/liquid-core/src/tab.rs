use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ReadDoc};
use serde::{Deserialize, Serialize};

use crate::model::{self, NAME, ROW_FILTER, ROW_SORT, SORT};
use crate::{
    Cell, Database, Error, FieldId, FieldKind, Filter, GroupUnit, MAX_OPTIONS, Place, Sort, TabId,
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
        }
    }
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
                    folded: stored(entry.get(FOLDED)).unwrap_or_default(),
                    totals: stored(entry.get(TOTALS)).unwrap_or_default(),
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
    let sort = model::sort_at(&[], Place::First)?;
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
    TabSetup {
        folded: if group.is_some() {
            setup.folded.clone()
        } else {
            Vec::new()
        },
        group,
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

pub(crate) fn check(
    database: &Database,
    before: Option<&TabSetup>,
    after: &TabSetup,
) -> Result<(), Error> {
    let kept = |same: fn(&TabSetup, &TabSetup) -> bool| before.is_some_and(|b| same(b, after));
    let kind = |field| database.field(field).map(|field| field.kind);
    if let Some(group) = &after.group
        && !kept(|a, b| a.group == b.group)
        && !matches!(
            kind(group)?,
            FieldKind::Select
                | FieldKind::Checkbox
                | FieldKind::Text
                | FieldKind::Number
                | FieldKind::Date
        )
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
        if after.folded.len() > MAX_OPTIONS + 1 {
            return Err(Error::TooMany);
        }
        let group = |cell: &Cell| matches!(cell, Cell::Empty | Cell::Select(_) | Cell::Checkbox(_));
        if !after.folded.iter().all(group) {
            return Err(Error::WrongKind);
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
    let siblings = model::sorted_in(doc, &tabs);
    if siblings.len() >= MAX_TABS {
        return Err(Error::TooMany);
    }
    let sort = model::sort_at(&siblings, place.map(|tab| tab.as_str()))?;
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
    let siblings: Vec<_> = model::sorted_in(doc, &tabs)
        .into_iter()
        .filter(|sibling| sibling.id != tab.as_str())
        .collect();
    let sort = model::sort_after(&siblings, after.map(TabId::as_str))?;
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
            FOLDED,
            (!setup.folded.is_empty())
                .then(|| encode(&setup.folded))
                .transpose()?,
        ),
        (
            TOTALS,
            (!setup.totals.is_empty())
                .then(|| encode(&setup.totals))
                .transpose()?,
        ),
    ])
}

fn encode<T: Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| Error::WrongKind)
}

#[cfg(test)]
mod tests {
    use automerge::{ActorId, ReadDoc};

    use super::{Layout, TabSetup};
    use crate::model::{self, ROW_FILTER, ROW_SORT, TABLE, VIEWS};
    use crate::{FieldId, Filter, Match, Sort, TabId};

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
}
