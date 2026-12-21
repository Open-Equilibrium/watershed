use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId};
use serde::{Deserialize, Serialize};

use crate::model::{self, Entry, NAME, SORT};
use crate::workspace::{Workspace, Written};
use crate::{Created, Document, Error, Limit, Place, SourceId, SourceTabId, Store};

const TABS: &str = "tabs";
const LIST: &str = "list";
const SETUP: &str = "setup";
const MAX_SOURCE_TABS: usize = 48;
const MAX_NAME: usize = 80;
const MAX_KEY: usize = 32;
const MAX_VALUE: usize = 64;
const MAX_FILTERS: usize = 8;
const MAX_COLUMNS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceList {
    PullRequests,
    Issues,
    Branches,
}

impl SourceList {
    const ALL: [Self; 3] = [Self::PullRequests, Self::Issues, Self::Branches];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::PullRequests => "pulls",
            Self::Issues => "issues",
            Self::Branches => "branches",
        }
    }

    pub(crate) fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|list| list.key() == key)
    }

    fn fields(self) -> &'static [&'static str] {
        match self {
            Self::PullRequests => &["state", "involvement", "draft", "review", "checks"],
            Self::Issues => &["state", "involvement", "labels", "assignee"],
            Self::Branches => &["pull_request"],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFilter {
    pub field: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceTabSetup {
    #[serde(default)]
    pub filters: Vec<SourceFilter>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub hidden: Vec<String>,
    #[serde(default)]
    pub order: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceTab {
    pub id: SourceTabId,
    pub list: SourceList,
    pub name: String,
    pub setup: SourceTabSetup,
}

type Filters = &'static [(&'static str, &'static str)];

fn defaults(list: SourceList) -> (&'static [&'static str], &'static [(&'static str, Filters)]) {
    match list {
        SourceList::PullRequests => (
            &["branch", "labels", "created"],
            &[
                ("Open", &[("state", "open")]),
                ("Reviewing", &[("involvement", "reviewing")]),
                ("Authored", &[("involvement", "authored")]),
                ("Closed", &[("state", "closed")]),
            ],
        ),
        SourceList::Issues => (
            &["created", "closed"],
            &[
                ("Open", &[("state", "open")]),
                ("Assigned to me", &[("involvement", "assigned")]),
                ("Opened by me", &[("involvement", "authored")]),
                ("Closed", &[("state", "closed")]),
            ],
        ),
        SourceList::Branches => (
            &[],
            &[
                ("All", &[]),
                ("With pull request", &[("pull_request", "with")]),
                ("Without", &[("pull_request", "without")]),
            ],
        ),
    }
}

pub(crate) fn seed(content: &mut AutoCommit) -> Result<(), Error> {
    let tabs = model::ensure_map(content, TABS)?;
    for list in SourceList::ALL {
        let (hidden, named) = defaults(list);
        for (name, filters) in named {
            let filters = filters.iter().map(|&(field, value)| SourceFilter {
                field: field.into(),
                value: value.into(),
            });
            let setup = SourceTabSetup {
                filters: filters.collect(),
                hidden: hidden.iter().map(|&column| column.into()).collect(),
                ..SourceTabSetup::default()
            };
            insert(content, &tabs, list, name, &setup, Place::Last)?;
        }
    }
    Ok(())
}

fn insert(
    content: &mut AutoCommit,
    tabs: &ObjId,
    list: SourceList,
    name: &str,
    setup: &SourceTabSetup,
    place: Place<&str>,
) -> Result<SourceTabId, Error> {
    let id = SourceTabId::new()?;
    let sort = model::sort_at(&of_list(content, tabs, list), place)?;
    let setup = encode(setup)?;
    let fields = [
        (SORT, sort.as_str()),
        (NAME, name),
        (LIST, list.key()),
        (SETUP, setup.as_str()),
    ];
    model::insert_in(content, tabs, id.as_str(), &fields)?;
    Ok(id)
}

fn check(list: SourceList, name: &str, setup: &SourceTabSetup) -> Result<(), Error> {
    if name.trim().is_empty() {
        return Err(Error::WrongKind);
    }
    if name.chars().count() > MAX_NAME {
        return Err(Error::TooLong);
    }
    if setup.filters.len() > MAX_FILTERS {
        return Err(Error::TooMany);
    }
    for filter in &setup.filters {
        let known = list.fields().contains(&filter.field.as_str());
        if !known || filter.value.is_empty() || filter.value.len() > MAX_VALUE {
            return Err(Error::WrongKind);
        }
    }
    if setup.hidden.len() + setup.order.len() > MAX_COLUMNS {
        return Err(Error::TooMany);
    }
    let keys = setup.sort.iter().chain(&setup.hidden).chain(&setup.order);
    if keys
        .clone()
        .any(|key| key.is_empty() || key.len() > MAX_KEY)
    {
        return Err(Error::WrongKind);
    }
    Ok(())
}

fn unreadable(error: impl ToString) -> Error {
    Error::Document(error.to_string())
}

fn encode(setup: &SourceTabSetup) -> Result<String, Error> {
    serde_json::to_string(setup).map_err(unreadable)
}

fn of_list(content: &AutoCommit, tabs: &ObjId, list: SourceList) -> Vec<Entry> {
    let mut entries = model::sorted_in(content, tabs);
    entries.retain(|entry| entry.get(LIST) == Some(list.key()));
    entries
}

fn list_of(key: Option<&str>) -> Result<SourceList, Error> {
    key.and_then(SourceList::parse)
        .ok_or_else(|| unreadable("a View tab without a list"))
}

fn tab_of(entry: &Entry) -> Result<SourceTab, Error> {
    Ok(SourceTab {
        id: SourceTabId::stored(&entry.id),
        list: list_of(entry.get(LIST))?,
        name: entry.get(NAME).unwrap_or_default().to_string(),
        setup: serde_json::from_str(entry.get(SETUP).unwrap_or("{}")).map_err(unreadable)?,
    })
}

struct Tabs<'a> {
    content: &'a mut AutoCommit,
    map: ObjId,
    written: Written,
}

impl Tabs<'_> {
    fn entry(&self, tab: &SourceTabId) -> Result<(ObjId, SourceList), Error> {
        let entry = model::live_in(self.content, &self.map, tab.as_str()).ok_or(Error::NotFound)?;
        let list = list_of(model::string(self.content, &entry, LIST).as_deref())?;
        Ok((entry, list))
    }
}

impl<S: Store> Workspace<S> {
    pub fn source_tabs(&mut self, source: &SourceId) -> Result<Vec<SourceTab>, Error> {
        self.area_of_source(source)?;
        let content = self.doc(&Document::Source(source.clone()))?;
        model::sorted(content, TABS).iter().map(tab_of).collect()
    }

    fn repository_tabs(&mut self, source: &SourceId) -> Result<Tabs<'_>, Error> {
        let area = self.area_of_source(source)?;
        self.repository_of(source)?;
        let content = self.doc(&Document::Source(source.clone()))?;
        Ok(Tabs {
            map: model::ensure_map(content, TABS)?,
            content,
            written: Written::source(source, area),
        })
    }

    pub(crate) fn write_add_source_tab(
        &mut self,
        source: &SourceId,
        after: Option<&SourceTabId>,
        list: SourceList,
        name: &str,
        setup: &SourceTabSetup,
    ) -> Result<Written, Error> {
        check(list, name, setup)?;
        let mut tabs = self.repository_tabs(source)?;
        if model::sorted_in(tabs.content, &tabs.map).len() >= MAX_SOURCE_TABS {
            return Err(Error::Limit(Limit {
                name: "View tabs",
                value: MAX_SOURCE_TABS,
            }));
        }
        let place = after.map_or(Place::First, |after| Place::After(after.as_str()));
        let id = insert(tabs.content, &tabs.map, list, name, setup, place)?;
        tabs.written.created = Some(Created::SourceTab(id));
        Ok(tabs.written)
    }

    pub(crate) fn write_update_source_tab(
        &mut self,
        source: &SourceId,
        tab: &SourceTabId,
        name: &str,
        setup: &SourceTabSetup,
    ) -> Result<Written, Error> {
        let tabs = self.repository_tabs(source)?;
        let (entry, list) = tabs.entry(tab)?;
        check(list, name, setup)?;
        tabs.content.put(&entry, NAME, name)?;
        tabs.content.put(&entry, SETUP, encode(setup)?)?;
        Ok(tabs.written)
    }

    pub(crate) fn write_move_source_tab(
        &mut self,
        source: &SourceId,
        tab: &SourceTabId,
        place: Place<&SourceTabId>,
    ) -> Result<Written, Error> {
        let tabs = self.repository_tabs(source)?;
        let (entry, list) = tabs.entry(tab)?;
        let mut siblings = of_list(tabs.content, &tabs.map, list);
        siblings.retain(|known| known.id != tab.as_str());
        let sort = model::sort_at(&siblings, place.map(SourceTabId::as_str))?;
        tabs.content.put(&entry, SORT, sort)?;
        Ok(tabs.written)
    }

    pub(crate) fn write_remove_source_tab(
        &mut self,
        source: &SourceId,
        tab: &SourceTabId,
    ) -> Result<Written, Error> {
        let tabs = self.repository_tabs(source)?;
        let (entry, _) = tabs.entry(tab)?;
        model::mark_deleted(tabs.content, &entry)?;
        Ok(tabs.written)
    }
}
