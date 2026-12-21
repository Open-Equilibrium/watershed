use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjType, ROOT};
use serde::{Deserialize, Serialize};

use crate::model::{self, KIND, NAME, PAGES};
use crate::source::{self, REPOSITORY, SourceKind};
use crate::source_tab::{self, TABS};
use crate::workspace::{Workspace, Written};
use crate::{AreaId, Changed, Created, Document, Error, Limit, PageId, SourceId, Store};

pub(crate) const REPO_OWNER: &str = "repository-owner";
const MAX_OWNER: usize = 39;
const MAX_NAME: usize = 100;
const MAX_REPOSITORY_SOURCES: usize = 200;
const ALREADY_ADDED: &str = "Already added";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repository {
    pub owner: String,
    pub name: String,
}

fn identity(repository: &Repository) -> (String, String) {
    (
        repository.owner.to_ascii_lowercase(),
        repository.name.to_ascii_lowercase(),
    )
}

fn check(repository: &Repository) -> Result<(), Error> {
    let owner = repository.owner.as_bytes();
    let name = repository.name.as_str();
    let owner_ok = (1..=MAX_OWNER).contains(&owner.len())
        && owner
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    let name_ok = (1..=MAX_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        && name != "."
        && name != "..";
    if owner_ok && name_ok {
        Ok(())
    } else {
        Err(Error::WrongKind)
    }
}

fn repository_document(
    device: &automerge::ActorId,
    repository: &Repository,
) -> Result<AutoCommit, Error> {
    let mut content = model::document(device);
    content.put(ROOT, NAME, repository.name.as_str())?;
    content.put(ROOT, KIND, REPOSITORY)?;
    content.put(ROOT, REPO_OWNER, repository.owner.as_str())?;
    let tabs = content.put_object(ROOT, TABS, ObjType::Map)?;
    source_tab::seed(&mut content, &tabs)?;
    Ok(content)
}

impl<S: Store> Workspace<S> {
    pub(crate) fn repositories(&mut self) -> Result<Vec<(SourceId, Repository)>, Error> {
        let mut found = Vec::new();
        for area in model::areas(self.doc(&Document::Workspace)?) {
            let ids = source::live_ids(self.doc(&Document::Area(area.id.clone()))?);
            for id in ids {
                let source = SourceId::stored(&id);
                if let (_, SourceKind::Repository { owner, name }) = self.source_content(&source)? {
                    found.push((source, Repository { owner, name }));
                }
            }
        }
        Ok(found)
    }

    pub(crate) fn refuse_repository_clash(
        &mut self,
        before: &[(SourceId, Repository)],
    ) -> Result<(), Error> {
        let after = self.repositories()?;
        let clash = after.iter().any(|(source, repository)| {
            let changed = !before.contains(&(source.clone(), repository.clone()));
            changed
                && after.iter().any(|(other, known)| {
                    other != source && identity(known) == identity(repository)
                })
        });
        if clash {
            return Err(Error::Refused(ALREADY_ADDED.into()));
        }
        Ok(())
    }

    pub(crate) fn repository_of(&mut self, source: &SourceId) -> Result<Repository, Error> {
        match self.source_content(source)? {
            (_, SourceKind::Repository { owner, name }) => Ok(Repository { owner, name }),
            _ => Err(Error::WrongKind),
        }
    }

    pub(crate) fn write_add_repositories(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        repositories: &[Repository],
    ) -> Result<Written, Error> {
        if repositories.is_empty() {
            return Err(Error::NoChange);
        }
        let mut known: Vec<(String, String)> = self
            .repositories()?
            .iter()
            .map(|(_, repository)| identity(repository))
            .collect();
        for repository in repositories {
            check(repository)?;
            let identity = identity(repository);
            if known.contains(&identity) {
                return Err(Error::Refused(ALREADY_ADDED.into()));
            }
            known.push(identity);
        }
        if known.len() > MAX_REPOSITORY_SOURCES {
            return Err(Error::Limit(Limit {
                name: "GitHub repositories",
                value: MAX_REPOSITORY_SOURCES,
            }));
        }
        if let Some(parent) = parent {
            model::live(
                self.doc(&Document::Area(area.clone()))?,
                PAGES,
                parent.as_str(),
            )
            .ok_or(Error::NotFound)?;
        }
        let mut written = Written::new(Document::Area(area.clone()), Changed::Pages(area.clone()));
        let mut ids = Vec::new();
        for repository in repositories {
            let id = SourceId::new()?;
            source::place_source(self.doc(&Document::Area(area.clone()))?, parent, &id)?;
            let content = repository_document(&self.device, repository)?;
            written.touched.push(Document::Source(id.clone()));
            written.new.push((Document::Source(id.clone()), content));
            ids.push(id);
        }
        written.created = Some(Created::Sources(ids));
        Ok(written)
    }

    pub(crate) fn write_change_repository(
        &mut self,
        source: &SourceId,
        repository: &Repository,
    ) -> Result<Written, Error> {
        check(repository)?;
        let area = self.area_of_source(source)?;
        self.repository_of(source)?;
        let wanted = identity(repository);
        let taken = self
            .repositories()?
            .iter()
            .any(|(known, other)| known != source && identity(other) == wanted);
        if taken {
            return Err(Error::Refused(ALREADY_ADDED.into()));
        }
        let content = self.doc(&Document::Source(source.clone()))?;
        content.put(ROOT, REPO_OWNER, repository.owner.as_str())?;
        content.put(ROOT, NAME, repository.name.as_str())?;
        Ok(Written::new(
            Document::Source(source.clone()),
            Changed::Pages(area),
        ))
    }
}
