use serde::{Deserialize, Serialize};

use crate::workspace::{Workspace, Written};
use crate::{Error, Place, SourceId, SourceTabId, Store};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceList {
    PullRequests,
    Issues,
    Branches,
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

impl<S: Store> Workspace<S> {
    pub fn source_tabs(&mut self, source: &SourceId) -> Result<Vec<SourceTab>, Error> {
        self.area_of_source(source)?;
        Ok(Vec::new())
    }

    pub(crate) fn write_add_source_tab(
        &mut self,
        _source: &SourceId,
        _after: Option<&SourceTabId>,
        _list: SourceList,
        _name: &str,
        _setup: &SourceTabSetup,
    ) -> Result<Written, Error> {
        Err(Error::NotFound)
    }

    pub(crate) fn write_update_source_tab(
        &mut self,
        _source: &SourceId,
        _tab: &SourceTabId,
        _name: &str,
        _setup: &SourceTabSetup,
    ) -> Result<Written, Error> {
        Err(Error::NotFound)
    }

    pub(crate) fn write_move_source_tab(
        &mut self,
        _source: &SourceId,
        _tab: &SourceTabId,
        _place: Place<&SourceTabId>,
    ) -> Result<Written, Error> {
        Err(Error::NotFound)
    }

    pub(crate) fn write_remove_source_tab(
        &mut self,
        _source: &SourceId,
        _tab: &SourceTabId,
    ) -> Result<Written, Error> {
        Err(Error::NotFound)
    }
}
