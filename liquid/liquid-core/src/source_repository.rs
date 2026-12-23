use automerge::ROOT;
use automerge::transaction::Transactable;
use serde::{Deserialize, Serialize};

use crate::model::{self, KIND, NAME};
use crate::root_map;
use crate::source::{self, REPO_OWNER, REPOSITORY, SourceKind};
use crate::source_tab;
use crate::workspace::{Workspace, Written};
use crate::{AreaId, Created, Document, Error, Limit, PageId, SourceId, Store};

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
    let fits = |text: &str, longest: usize, symbols: &[u8]| {
        (1..=longest).contains(&text.len())
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || symbols.contains(&byte))
    };
    if fits(&repository.owner, MAX_OWNER, b"-_")
        && fits(&repository.name, MAX_NAME, b"-_.")
        && !matches!(repository.name.as_str(), "." | "..")
    {
        Ok(())
    } else {
        Err(Error::WrongKind)
    }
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
        let held = self.repositories()?;
        let mut known: Vec<_> = held.iter().map(|(_, held)| identity(held)).collect();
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
        let mut written = Written::pages(area);
        let mut ids = Vec::new();
        for repository in repositories {
            let mut content = root_map::document(root_map::SOURCE, &self.device);
            content.put(ROOT, NAME, repository.name.as_str())?;
            content.put(ROOT, KIND, REPOSITORY)?;
            content.put(ROOT, REPO_OWNER, repository.owner.as_str())?;
            source_tab::seed(&mut content)?;
            ids.push(self.place_source(area, parent, content, &mut written)?);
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
        let mut held = self.repositories()?.into_iter();
        if held.any(|(known, held)| known != *source && identity(&held) == wanted) {
            return Err(Error::Refused(ALREADY_ADDED.into()));
        }
        let content = self.doc(&Document::Source(source.clone()))?;
        content.put(ROOT, REPO_OWNER, repository.owner.as_str())?;
        content.put(ROOT, NAME, repository.name.as_str())?;
        Ok(Written::source(source, area))
    }
}
