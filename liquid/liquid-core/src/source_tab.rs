use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ROOT};
use serde::{Deserialize, Serialize};

use crate::model::{self, Entry, NAME, SORT};
use crate::workspace::{Workspace, Written};
use crate::{Changed, Created, Document, Error, Limit, Place, SourceId, SourceTabId, Store};

pub(crate) const TABS: &str = "tabs";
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
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::PullRequests => "pulls",
            Self::Issues => "issues",
            Self::Branches => "branches",
        }
    }

    pub(crate) fn parse(key: &str) -> Option<Self> {
        match key {
            "pulls" => Some(Self::PullRequests),
            "issues" => Some(Self::Issues),
            "branches" => Some(Self::Branches),
            _ => None,
        }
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

fn filters(pairs: &[(&str, &str)]) -> SourceTabSetup {
    SourceTabSetup {
        filters: pairs
            .iter()
            .map(|(field, value)| SourceFilter {
                field: (*field).into(),
                value: (*value).into(),
            })
            .collect(),
        ..SourceTabSetup::default()
    }
}

fn defaults(list: SourceList) -> Vec<(&'static str, SourceTabSetup)> {
    match list {
        SourceList::PullRequests => vec![
            ("Open", filters(&[("state", "open")])),
            ("Reviewing", filters(&[("involvement", "reviewing")])),
            ("Authored", filters(&[("involvement", "authored")])),
            ("Closed", filters(&[("state", "closed")])),
        ],
        SourceList::Issues => vec![
            ("Open", filters(&[("state", "open")])),
            ("Assigned to me", filters(&[("involvement", "assigned")])),
            ("Opened by me", filters(&[("involvement", "authored")])),
            ("Closed", filters(&[("state", "closed")])),
        ],
        SourceList::Branches => vec![
            ("All", SourceTabSetup::default()),
            ("With pull request", filters(&[("pull_request", "with")])),
            ("Without", filters(&[("pull_request", "without")])),
        ],
    }
}

fn hidden_by_default(list: SourceList) -> &'static [&'static str] {
    match list {
        SourceList::PullRequests => &["branch", "labels", "created"],
        SourceList::Issues => &["created", "closed"],
        SourceList::Branches => &[],
    }
}

pub(crate) fn seed(content: &mut AutoCommit, tabs: &ObjId) -> Result<(), Error> {
    for list in [
        SourceList::PullRequests,
        SourceList::Issues,
        SourceList::Branches,
    ] {
        for (name, mut setup) in defaults(list) {
            setup.hidden = hidden_by_default(list)
                .iter()
                .map(|&column| column.into())
                .collect();
            let placed = of_list(model::sorted_in(content, tabs), list);
            let last = placed.last().map(|entry| entry.id.as_str());
            let sort = model::sort_after(&placed, last)?;
            let id = SourceTabId::new()?;
            let json = encode(&setup)?;
            model::insert_in(
                content,
                tabs,
                id.as_str(),
                &[
                    (SORT, sort.as_str()),
                    (NAME, name),
                    (LIST, list.key()),
                    (SETUP, json.as_str()),
                ],
            )?;
        }
    }
    Ok(())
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

fn encode(setup: &SourceTabSetup) -> Result<String, Error> {
    serde_json::to_string(setup).map_err(|error| Error::Document(error.to_string()))
}

fn of_list(entries: Vec<Entry>, list: SourceList) -> Vec<Entry> {
    entries
        .into_iter()
        .filter(|entry| entry.get(LIST) == Some(list.key()))
        .collect()
}

fn tab_of(entry: &Entry) -> Result<SourceTab, Error> {
    let list = entry
        .get(LIST)
        .and_then(SourceList::parse)
        .ok_or_else(|| Error::Document("a View tab without a list".into()))?;
    let setup = serde_json::from_str(entry.get(SETUP).unwrap_or("{}"))
        .map_err(|error| Error::Document(error.to_string()))?;
    Ok(SourceTab {
        id: SourceTabId::stored(&entry.id),
        list,
        name: entry.get(NAME).unwrap_or_default().to_string(),
        setup,
    })
}

fn tabs_map(content: &mut AutoCommit) -> Result<ObjId, Error> {
    match model::child(content, &ROOT, TABS) {
        Some(map) => Ok(map),
        None => Ok(content.put_object(ROOT, TABS, ObjType::Map)?),
    }
}

fn list_at(content: &AutoCommit, entry: &ObjId) -> Result<SourceList, Error> {
    model::string(content, entry, LIST)
        .as_deref()
        .and_then(SourceList::parse)
        .ok_or_else(|| Error::Document("a View tab without a list".into()))
}

impl<S: Store> Workspace<S> {
    pub fn source_tabs(&mut self, source: &SourceId) -> Result<Vec<SourceTab>, Error> {
        self.area_of_source(source)?;
        let content = self.doc(&Document::Source(source.clone()))?;
        let Some(map) = model::child(content, &ROOT, TABS) else {
            return Ok(Vec::new());
        };
        model::sorted_in(content, &map).iter().map(tab_of).collect()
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
        let area = self.area_of_source(source)?;
        self.repository_of(source)?;
        let id = SourceTabId::new()?;
        let content = self.doc(&Document::Source(source.clone()))?;
        let map = tabs_map(content)?;
        let all = model::sorted_in(content, &map);
        if all.len() >= MAX_SOURCE_TABS {
            return Err(Error::Limit(Limit {
                name: "View tabs",
                value: MAX_SOURCE_TABS,
            }));
        }
        let placed = of_list(all, list);
        let place = after.map_or(Place::First, |after| Place::After(after.as_str()));
        let sort = model::sort_at(&placed, place)?;
        let json = encode(setup)?;
        model::insert_in(
            content,
            &map,
            id.as_str(),
            &[
                (SORT, sort.as_str()),
                (NAME, name),
                (LIST, list.key()),
                (SETUP, json.as_str()),
            ],
        )?;
        let mut written = Written::new(Document::Source(source.clone()), Changed::Pages(area));
        written.created = Some(Created::SourceTab(id));
        Ok(written)
    }

    pub(crate) fn write_update_source_tab(
        &mut self,
        source: &SourceId,
        tab: &SourceTabId,
        name: &str,
        setup: &SourceTabSetup,
    ) -> Result<Written, Error> {
        let area = self.area_of_source(source)?;
        self.repository_of(source)?;
        let content = self.doc(&Document::Source(source.clone()))?;
        let map = tabs_map(content)?;
        let entry = model::live_in(content, &map, tab.as_str()).ok_or(Error::NotFound)?;
        let list = list_at(content, &entry)?;
        check(list, name, setup)?;
        let json = encode(setup)?;
        content.put(&entry, NAME, name)?;
        content.put(&entry, SETUP, json)?;
        Ok(Written::new(
            Document::Source(source.clone()),
            Changed::Pages(area),
        ))
    }

    pub(crate) fn write_move_source_tab(
        &mut self,
        source: &SourceId,
        tab: &SourceTabId,
        place: Place<&SourceTabId>,
    ) -> Result<Written, Error> {
        let area = self.area_of_source(source)?;
        self.repository_of(source)?;
        let content = self.doc(&Document::Source(source.clone()))?;
        let map = tabs_map(content)?;
        let entry = model::live_in(content, &map, tab.as_str()).ok_or(Error::NotFound)?;
        let list = list_at(content, &entry)?;
        let siblings: Vec<Entry> = of_list(model::sorted_in(content, &map), list)
            .into_iter()
            .filter(|known| known.id != tab.as_str())
            .collect();
        let sort = model::sort_at(&siblings, place.map(SourceTabId::as_str))?;
        content.put(&entry, SORT, sort)?;
        Ok(Written::new(
            Document::Source(source.clone()),
            Changed::Pages(area),
        ))
    }

    pub(crate) fn write_remove_source_tab(
        &mut self,
        source: &SourceId,
        tab: &SourceTabId,
    ) -> Result<Written, Error> {
        let area = self.area_of_source(source)?;
        self.repository_of(source)?;
        let content = self.doc(&Document::Source(source.clone()))?;
        let map = tabs_map(content)?;
        let entry = model::live_in(content, &map, tab.as_str()).ok_or(Error::NotFound)?;
        model::mark_deleted(content, &entry)?;
        Ok(Written::new(
            Document::Source(source.clone()),
            Changed::Pages(area),
        ))
    }
}
