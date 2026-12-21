use liquid_core::{
    AreaId, Created, Error, FileEntry, Mutation, Origin, PageId, Place, Repository, Request, Shown,
    SourceEntry, SourceFilter, SourceId, SourceKind, SourceList, SourceTab, SourceTabId,
    SourceTabSetup,
};

use super::replica::LiquidWorkspace;
use super::workspace::{id, message};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSourceKind {
    File,
    Folder,
    Repository,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSourceRepository {
    pub owner: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSource {
    pub id: String,
    pub parent: Option<String>,
    pub name: String,
    pub kind: BridgeSourceKind,
    pub repository: Option<BridgeSourceRepository>,
    pub protected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSourceList {
    PullRequests,
    Issues,
    Branches,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSourceFilter {
    pub field: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSourceTabSetup {
    pub filters: Vec<BridgeSourceFilter>,
    pub sort: Option<String>,
    pub hidden: Vec<String>,
    pub order: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSourceTab {
    pub id: String,
    pub list: BridgeSourceList,
    pub name: String,
    pub setup: BridgeSourceTabSetup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeRead {
    Read,
    Missing,
    TooLarge,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFileEntry {
    pub name: String,
    pub folder: bool,
    pub size: u64,
    pub modified: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFolder {
    pub read: BridgeRead,
    pub entries: Vec<BridgeFileEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeFileView {
    Table,
    Text,
    Image,
    Pdf,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeColumn {
    pub id: String,
    pub name: String,
    pub number: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSourceFile {
    pub read: BridgeRead,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub modified: Option<i64>,
    pub shown: BridgeFileView,
    pub columns: Vec<BridgeColumn>,
    pub rows: Vec<Vec<String>>,
    pub text: Option<String>,
    pub bytes: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSourceUser {
    pub page: String,
    pub block: String,
}

fn read_of(error: &Error) -> Option<BridgeRead> {
    match error {
        Error::NotFound => Some(BridgeRead::Missing),
        Error::TooLarge => Some(BridgeRead::TooLarge),
        Error::WrongKind => Some(BridgeRead::Unreadable),
        _ => None,
    }
}

impl BridgeSource {
    fn of(entry: SourceEntry) -> Self {
        let (kind, repository) = match entry.kind {
            SourceKind::File => (BridgeSourceKind::File, None),
            SourceKind::Folder => (BridgeSourceKind::Folder, None),
            SourceKind::Repository { owner, name } => (
                BridgeSourceKind::Repository,
                Some(BridgeSourceRepository { owner, name }),
            ),
        };
        Self {
            id: entry.id.to_string(),
            parent: entry.parent.map(|parent| parent.to_string()),
            name: entry.name,
            protected: entry.protected,
            kind,
            repository,
        }
    }
}

impl BridgeSourceTab {
    fn of(tab: SourceTab) -> Self {
        Self {
            id: tab.id.to_string(),
            list: bridge_list(tab.list),
            name: tab.name,
            setup: BridgeSourceTabSetup {
                filters: tab
                    .setup
                    .filters
                    .into_iter()
                    .map(|filter| BridgeSourceFilter {
                        field: filter.field,
                        value: filter.value,
                    })
                    .collect(),
                sort: tab.setup.sort,
                hidden: tab.setup.hidden,
                order: tab.setup.order,
            },
        }
    }
}

fn bridge_list(list: SourceList) -> BridgeSourceList {
    match list {
        SourceList::PullRequests => BridgeSourceList::PullRequests,
        SourceList::Issues => BridgeSourceList::Issues,
        SourceList::Branches => BridgeSourceList::Branches,
    }
}

fn list(list: BridgeSourceList) -> SourceList {
    match list {
        BridgeSourceList::PullRequests => SourceList::PullRequests,
        BridgeSourceList::Issues => SourceList::Issues,
        BridgeSourceList::Branches => SourceList::Branches,
    }
}

fn setup(setup: BridgeSourceTabSetup) -> SourceTabSetup {
    SourceTabSetup {
        filters: setup
            .filters
            .into_iter()
            .map(|filter| SourceFilter {
                field: filter.field,
                value: filter.value,
            })
            .collect(),
        sort: setup.sort,
        hidden: setup.hidden,
        order: setup.order,
    }
}

fn repository(repository: BridgeSourceRepository) -> Repository {
    Repository {
        owner: repository.owner,
        name: repository.name,
    }
}

fn tab(text: String) -> Result<SourceTabId, String> {
    id(&Some(text), SourceTabId::parse, "View tab")
}

impl BridgeFileEntry {
    fn of(entry: FileEntry) -> Self {
        Self {
            name: entry.name,
            folder: entry.folder,
            size: entry.size,
            modified: entry.modified,
        }
    }
}

fn source(text: String) -> Result<SourceId, String> {
    id(&Some(text), SourceId::parse, "source")
}

impl LiquidWorkspace {
    pub fn sources(&self, area: String) -> Result<Vec<BridgeSource>, String> {
        let area = id(&Some(area), AreaId::parse, "area")?;
        let mut inner = self.state()?;
        let listed = inner.workspace.sources(&area).map_err(message)?;
        Ok(listed.into_iter().map(BridgeSource::of).collect())
    }

    pub fn source_path(&self, source_id: String) -> Result<Option<String>, String> {
        let source = source(source_id)?;
        self.state()?
            .workspace
            .source_path(&source)
            .map_err(message)
    }

    pub fn add_source(
        &self,
        area: String,
        parent: Option<String>,
        path: String,
    ) -> Result<String, String> {
        let area = id(&Some(area), AreaId::parse, "area")?;
        let parent = parent
            .map(|parent| id(&Some(parent), PageId::parse, "page"))
            .transpose()?;
        let mut added = None;
        self.change(|workspace, actor| {
            let applied = workspace.add_source(actor, &area, parent.as_ref(), &path)?;
            if let Some(Created::Source(source)) = &applied.created {
                added = Some(source.to_string());
            }
            Ok(applied)
        })
        .map_err(message)?;
        added.ok_or_else(|| "no Source was added".into())
    }

    pub fn rename_source(&self, source_id: String, name: String) -> Result<(), String> {
        let source = source(source_id)?;
        self.edit(Mutation::RenameSource { source, name })
    }

    pub fn remove_source(&self, source_id: String) -> Result<(), String> {
        let source = source(source_id)?;
        self.edit(Mutation::RemoveSource { source })
    }

    pub fn move_source(
        &self,
        source_id: String,
        parent: Option<String>,
        after: Option<String>,
    ) -> Result<(), String> {
        let source = source(source_id)?;
        let parent = parent
            .map(|parent| id(&Some(parent), PageId::parse, "page"))
            .transpose()?;
        let place = match after {
            Some(after) => Place::After(id(&Some(after), SourceId::parse, "source")?),
            None => Place::Last,
        };
        self.edit(Mutation::MoveSource {
            source,
            parent,
            place,
        })
    }

    fn edit(&self, mutation: Mutation) -> Result<(), String> {
        self.change(|workspace, actor| {
            workspace.apply(Request {
                actor: actor.clone(),
                origin: Origin::Ui,
                mutation,
            })
        })
        .map(|_| ())
        .map_err(message)
    }

    fn created(&self, mutation: Mutation) -> Result<Created, String> {
        let mut created = None;
        self.change(|workspace, actor| {
            let applied = workspace.apply(Request {
                actor: actor.clone(),
                origin: Origin::Ui,
                mutation,
            })?;
            created = applied.created.clone();
            Ok(applied)
        })
        .map_err(message)?;
        created.ok_or_else(|| "nothing was created".into())
    }

    pub fn add_repositories(
        &self,
        area: String,
        parent: Option<String>,
        repositories: Vec<BridgeSourceRepository>,
    ) -> Result<Vec<String>, String> {
        let area = id(&Some(area), AreaId::parse, "area")?;
        let parent = parent
            .map(|parent| id(&Some(parent), PageId::parse, "page"))
            .transpose()?;
        match self.created(Mutation::AddRepositories {
            area,
            parent,
            repositories: repositories.into_iter().map(repository).collect(),
        })? {
            Created::Sources(added) => Ok(added.iter().map(ToString::to_string).collect()),
            _ => Err("no Source was added".into()),
        }
    }

    pub fn change_repository(
        &self,
        source_id: String,
        repository_to: BridgeSourceRepository,
    ) -> Result<(), String> {
        let source = source(source_id)?;
        self.edit(Mutation::ChangeRepository {
            source,
            repository: repository(repository_to),
        })
    }

    pub fn follow_repository_rename(
        &self,
        source_id: String,
        repository_to: BridgeSourceRepository,
    ) -> Result<(), String> {
        let source = source(source_id)?;
        self.edit(Mutation::FollowRepositoryRename {
            source,
            repository: repository(repository_to),
        })
    }

    pub fn source_tabs(&self, source_id: String) -> Result<Vec<BridgeSourceTab>, String> {
        let source = source(source_id)?;
        let tabs = self
            .state()?
            .workspace
            .source_tabs(&source)
            .map_err(message)?;
        Ok(tabs.into_iter().map(BridgeSourceTab::of).collect())
    }

    pub fn add_source_tab(
        &self,
        source_id: String,
        after: Option<String>,
        list: BridgeSourceList,
        name: String,
        tab_setup: BridgeSourceTabSetup,
    ) -> Result<String, String> {
        let source = source(source_id)?;
        let after = after.map(tab).transpose()?;
        match self.created(Mutation::AddSourceTab {
            source,
            after,
            list: self::list(list),
            name,
            setup: setup(tab_setup),
        })? {
            Created::SourceTab(added) => Ok(added.to_string()),
            _ => Err("no View tab was added".into()),
        }
    }

    pub fn update_source_tab(
        &self,
        source_id: String,
        tab_id: String,
        name: String,
        tab_setup: BridgeSourceTabSetup,
    ) -> Result<(), String> {
        let source = source(source_id)?;
        self.edit(Mutation::UpdateSourceTab {
            source,
            tab: tab(tab_id)?,
            name,
            setup: setup(tab_setup),
        })
    }

    pub fn move_source_tab(
        &self,
        source_id: String,
        tab_id: String,
        after: Option<String>,
    ) -> Result<(), String> {
        let source = source(source_id)?;
        let place = match after {
            Some(after) => Place::After(tab(after)?),
            None => Place::First,
        };
        self.edit(Mutation::MoveSourceTab {
            source,
            tab: tab(tab_id)?,
            place,
        })
    }

    pub fn remove_source_tab(&self, source_id: String, tab_id: String) -> Result<(), String> {
        let source = source(source_id)?;
        self.edit(Mutation::RemoveSourceTab {
            source,
            tab: tab(tab_id)?,
        })
    }

    pub fn read_through(&self, source_id: String) -> Result<Option<String>, String> {
        let source = source(source_id)?;
        self.state()?
            .workspace
            .read_through(&source)
            .map_err(message)
    }

    pub fn set_read_through(&self, source_id: String, host: Option<String>) -> Result<(), String> {
        if self.read_only {
            return Err("a version is read-only".into());
        }
        let source = source(source_id)?;
        let mut inner = self.state()?;
        let actor = liquid_core::Actor::Person(inner.workspace.owner().clone());
        inner
            .workspace
            .set_read_through(&actor, &source, host.as_deref())
            .map_err(message)
    }

    pub fn locate_source(&self, source_id: String, path: String) -> Result<(), String> {
        if self.read_only {
            return Err("a version is read-only".into());
        }
        let source = source(source_id)?;
        let mut inner = self.state()?;
        let actor = liquid_core::Actor::Person(inner.workspace.owner().clone());
        inner
            .workspace
            .locate_source(&actor, &source, &path)
            .map_err(message)
    }

    pub fn source_folder(&self, source_id: String, inside: String) -> Result<BridgeFolder, String> {
        let source = source(source_id)?;
        let root = self.state()?.workspace.source_root(&source);
        match root.and_then(|root| liquid_core::list_source(&root, &inside)) {
            Ok(entries) => Ok(BridgeFolder {
                read: BridgeRead::Read,
                entries: entries.into_iter().map(BridgeFileEntry::of).collect(),
            }),
            Err(error) => match read_of(&error) {
                Some(read) => Ok(BridgeFolder {
                    read,
                    entries: Vec::new(),
                }),
                None => Err(message(error)),
            },
        }
    }

    pub fn source_file(
        &self,
        source_id: String,
        inside: String,
    ) -> Result<BridgeSourceFile, String> {
        let source = source(source_id)?;
        let root = self.state()?.workspace.source_root(&source);
        let path = root.as_ref().ok().map(|root| {
            if inside.is_empty() {
                root.clone()
            } else {
                root.join(&inside)
            }
        });
        let mut answer = BridgeSourceFile {
            read: BridgeRead::Read,
            name: String::new(),
            path: String::new(),
            size: 0,
            modified: None,
            shown: BridgeFileView::Other,
            columns: Vec::new(),
            rows: Vec::new(),
            text: None,
            bytes: None,
        };
        let file = match root.and_then(|root| liquid_core::read_source(&root, &inside)) {
            Ok(file) => file,
            Err(error) => {
                answer.read = read_of(&error).ok_or_else(|| message(error))?;
                if matches!(answer.read, BridgeRead::TooLarge | BridgeRead::Unreadable)
                    && let Some(path) = path
                {
                    answer.name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    answer.path = path.to_string_lossy().into_owned();
                }
                return Ok(answer);
            }
        };
        answer.name = file.name;
        answer.path = file.path;
        answer.size = file.size;
        answer.modified = file.modified;
        answer.shown = match file.shown {
            Shown::Table(table) => {
                answer.columns = table
                    .columns
                    .into_iter()
                    .map(|column| BridgeColumn {
                        id: column.id.to_string(),
                        name: column.name,
                        number: column.number,
                    })
                    .collect();
                answer.rows = table.rows;
                BridgeFileView::Table
            }
            Shown::Text(text) => {
                answer.text = Some(text);
                BridgeFileView::Text
            }
            Shown::Image(bytes) => {
                answer.bytes = Some(bytes);
                BridgeFileView::Image
            }
            Shown::Pdf(bytes) => {
                answer.bytes = Some(bytes);
                BridgeFileView::Pdf
            }
            Shown::Other => BridgeFileView::Other,
        };
        Ok(answer)
    }

    pub fn source_users(&self, source_id: String) -> Result<Vec<BridgeSourceUser>, String> {
        let source = source(source_id)?;
        let mut inner = self.state()?;
        let users = inner.workspace.source_users(&source).map_err(message)?;
        Ok(users
            .into_iter()
            .map(|user| BridgeSourceUser {
                page: user.page.to_string(),
                block: user.block.to_string(),
            })
            .collect())
    }
}
