use serde::{Deserialize, Serialize};

use crate::workspace::{Workspace, Written};
use crate::{AreaId, Error, PageId, Store};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repository {
    pub owner: String,
    pub name: String,
}

impl<S: Store> Workspace<S> {
    pub(crate) fn write_add_repositories(
        &mut self,
        _area: &AreaId,
        _parent: Option<&PageId>,
        _repositories: &[Repository],
    ) -> Result<Written, Error> {
        Err(Error::NotFound)
    }

    pub(crate) fn write_change_repository(
        &mut self,
        _source: &crate::SourceId,
        _repository: &Repository,
    ) -> Result<Written, Error> {
        Err(Error::NotFound)
    }
}
