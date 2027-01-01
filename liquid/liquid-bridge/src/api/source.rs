use std::time::{Duration, Instant};

use liquid_core::{
    Actor, Changed, Created, Error, ListedFile, Mutation, Place, SourceId, SourceUser, Workspace,
};

use super::replica::LiquidWorkspace;
use crate::frb_generated::StreamSink;
use crate::given::{after_or, given};
use crate::message::message;
use crate::mirror::Mirror;
use crate::mirror::source::unread;
use crate::replica_store::Replica;
use crate::state::Inner;
use crate::stream::attach;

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
    pub gone: bool,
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
    pub ignored: Vec<BridgeFileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeListedFile {
    pub source: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeListed {
    pub files: Vec<BridgeListedFile>,
    pub more: bool,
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

const TAB: &str = "View tab";
const LISTED_AT_ONCE: usize = 1_000;
const ASK_AGAIN: Duration = Duration::from_millis(50);

impl LiquidWorkspace {
    pub fn sources(&self, area: String) -> Result<Vec<BridgeSource>, String> {
        let area = given(&area, "area")?;
        self.ask(|workspace| workspace.placed_sources(&area))
            .map(Mirror::mirror)
    }

    pub fn source_path(&self, source_id: String) -> Result<Option<String>, String> {
        let source = given(&source_id, "source")?;
        self.ask(|workspace| workspace.source_path(&source))
    }

    pub fn add_source(
        &self,
        area: String,
        parent: Option<String>,
        path: String,
    ) -> Result<String, String> {
        let area = given(&area, "area")?;
        let parent = given::<Option<_>>(&parent, "page")?;
        let added = self
            .change(|workspace, owner| workspace.add_source(owner, &area, parent.as_ref(), &path))
            .map_err(message)?;
        match added.created {
            Some(Created::Source(source)) => Ok(source.mirror()),
            _ => Err("no Source was added".into()),
        }
    }

    pub fn rename_source(&self, source_id: String, name: String) -> Result<(), String> {
        let source = given(&source_id, "source")?;
        self.edit(Mutation::RenameSource { source, name })
    }

    pub fn remove_source(&self, source_id: String) -> Result<String, String> {
        let source = given(&source_id, "source")?;
        Ok(self
            .done(Mutation::RemoveSource { source })?
            .action
            .to_string())
    }

    pub fn move_source(
        &self,
        source_id: String,
        parent: Option<String>,
        after: Option<String>,
    ) -> Result<(), String> {
        self.edit(Mutation::MoveSource {
            source: given(&source_id, "source")?,
            parent: given(&parent, "page")?,
            place: after_or(Place::Last, &after, "source")?,
        })
    }

    fn set_up(
        &self,
        source_id: &String,
        set: impl FnOnce(&mut Workspace<Replica>, &Actor, &SourceId) -> Result<(), Error>,
    ) -> Result<(), String> {
        let mut inner = self.writable().map_err(message)?;
        let source = given(source_id, "source")?;
        let owner = inner.owner();
        set(&mut inner.workspace, &owner, &source).map_err(message)
    }

    fn edit(&self, mutation: Mutation) -> Result<(), String> {
        self.done(mutation).map(drop)
    }

    pub fn add_repositories(
        &self,
        area: String,
        parent: Option<String>,
        repositories: Vec<BridgeSourceRepository>,
    ) -> Result<Vec<String>, String> {
        let added = self.done(Mutation::AddRepositories {
            area: given(&area, "area")?,
            parent: given(&parent, "page")?,
            repositories: repositories.mirror(),
        })?;
        match added.created {
            Some(Created::Sources(added)) => Ok(added.mirror()),
            _ => Err("no Source was added".into()),
        }
    }

    pub fn change_repository(
        &self,
        source_id: String,
        repository_to: BridgeSourceRepository,
    ) -> Result<(), String> {
        let source = given(&source_id, "source")?;
        self.edit(Mutation::ChangeRepository {
            source,
            repository: repository_to.mirror(),
        })
    }

    pub fn follow_repository_rename(
        &self,
        source_id: String,
        repository_from: BridgeSourceRepository,
        repository_to: BridgeSourceRepository,
    ) -> Result<(), String> {
        let source = given(&source_id, "source")?;
        self.edit(Mutation::FollowRepositoryRename {
            source,
            from: repository_from.mirror(),
            repository: repository_to.mirror(),
        })
    }

    pub fn source_tabs(&self, source_id: String) -> Result<Vec<BridgeSourceTab>, String> {
        let source = given(&source_id, "source")?;
        self.ask(|workspace| workspace.source_tabs(&source))
            .map(Mirror::mirror)
    }

    pub fn add_source_tab(
        &self,
        source_id: String,
        after: Option<String>,
        list: BridgeSourceList,
        name: String,
        tab_setup: BridgeSourceTabSetup,
    ) -> Result<String, String> {
        let added = self.done(Mutation::AddSourceTab {
            source: given(&source_id, "source")?,
            after: given(&after, TAB)?,
            list: list.mirror(),
            name,
            setup: tab_setup.mirror(),
        })?;
        match added.created {
            Some(Created::SourceTab(tab)) => Ok(tab.mirror()),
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
        let source = given(&source_id, "source")?;
        self.edit(Mutation::UpdateSourceTab {
            source,
            tab: given(&tab_id, TAB)?,
            name,
            setup: tab_setup.mirror(),
        })
    }

    pub fn move_source_tab(
        &self,
        source_id: String,
        tab_id: String,
        after: Option<String>,
    ) -> Result<(), String> {
        self.edit(Mutation::MoveSourceTab {
            source: given(&source_id, "source")?,
            tab: given(&tab_id, TAB)?,
            place: after_or(Place::First, &after, TAB)?,
        })
    }

    pub fn remove_source_tab(&self, source_id: String, tab_id: String) -> Result<(), String> {
        let source = given(&source_id, "source")?;
        self.edit(Mutation::RemoveSourceTab {
            source,
            tab: given(&tab_id, TAB)?,
        })
    }

    pub fn read_through(&self, source_id: String) -> Result<Option<String>, String> {
        let source = given(&source_id, "source")?;
        self.ask(|workspace| workspace.read_through(&source))
    }

    pub fn set_read_through(&self, source_id: String, host: Option<String>) -> Result<(), String> {
        self.set_up(&source_id, |workspace, owner, source| {
            workspace.set_read_through(owner, source, host.as_deref())
        })
    }

    pub fn locate_source(&self, source_id: String, path: String) -> Result<(), String> {
        self.set_up(&source_id, |workspace, owner, source| {
            workspace.locate_source(owner, source, &path)
        })
    }

    pub fn source_changed(&self, source_id: String) -> Result<(), String> {
        let source: SourceId = given(&source_id, "source")?;
        let mut inner = self.state()?;
        inner.notify(&[Changed::Source(source.clone())]);
        self.compute_values(&mut inner, |workspace| workspace.source_changed(&source))
    }

    pub fn values_shown(&self, page: String, block: String) -> Result<Vec<String>, String> {
        let (page, block) = (given(&page, "page")?, given(&block, "block")?);
        let mut inner = self.state()?;
        self.compute_values(&mut inner, |workspace| {
            workspace.values_shown(&page, &block)
        })?;
        let sources = inner.workspace.sources_of_values(&page, &block);
        Ok(sources.map_err(message)?.mirror())
    }

    pub(crate) fn compute_values(
        &self,
        inner: &mut Inner,
        compute: impl FnOnce(&mut Workspace<Replica>) -> Result<Vec<Changed>, Error>,
    ) -> Result<(), String> {
        if self.read_only {
            return Ok(());
        }
        let changed = compute(&mut inner.workspace).map_err(message)?;
        inner.notify(&changed);
        inner.release_unfollowed();
        Ok(())
    }

    pub fn source_folder(&self, source_id: String, inside: String) -> Result<BridgeFolder, String> {
        let source = given(&source_id, "source")?;
        let root = self.state()?.workspace.source_root(&source);
        let listed = root.and_then(|root| liquid_core::list_source(&root, &inside));
        let (read, folder) = match listed {
            Ok(folder) => (BridgeRead::Read, folder),
            Err(error) => (
                unread(&error).ok_or_else(|| message(error))?,
                Default::default(),
            ),
        };
        Ok(BridgeFolder {
            read,
            entries: folder.entries.mirror(),
            ignored: folder.ignored.mirror(),
        })
    }

    pub fn listed_files(
        &self,
        area: String,
        opened: Vec<BridgeListedFile>,
        sink: StreamSink<BridgeListed>,
    ) -> Result<(), String> {
        attach(sink, |deliver| self.listed_with(&area, &opened, deliver))
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn listed_with(
        &self,
        area: &String,
        opened: &[BridgeListedFile],
        mut deliver: impl FnMut(BridgeListed) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let area = given(area, "area")?;
        let roots = self.ask(|workspace| workspace.listed_roots(&area))?;
        let known = opened.iter().filter_map(|file| {
            let (source, path) = (SourceId::parse(&file.source)?, file.path.clone());
            Some(ListedFile { path, source })
        });
        let known: Vec<_> = known.collect();
        std::thread::spawn(move || {
            let mut part = |files, more| deliver(BridgeListed { files, more });
            let mut asked = Instant::now();
            let listed = liquid_core::list_files(&roots, &known, || {
                if asked.elapsed() < ASK_AGAIN {
                    return true;
                }
                asked = Instant::now();
                part(Vec::new(), false)
            });
            let Some(listed) = listed else { return };
            for files in listed.files.chunks(LISTED_AT_ONCE) {
                if !part(files.to_vec().mirror(), false) {
                    return;
                }
            }
            part(Vec::new(), listed.more);
        });
        Ok(())
    }

    pub fn source_file(
        &self,
        source_id: String,
        inside: String,
    ) -> Result<BridgeSourceFile, String> {
        let source = given(&source_id, "source")?;
        let root = self.state()?.workspace.source_root(&source);
        let path = root.as_ref().ok().map(|root| {
            if inside.is_empty() {
                root.clone()
            } else {
                root.join(&inside)
            }
        });
        match root.and_then(|root| liquid_core::read_source(&root, &inside)) {
            Ok(file) => Ok(file.mirror()),
            Err(error) => {
                let read = unread(&error).ok_or_else(|| message(error))?;
                Ok(BridgeSourceFile::unread(read, path.as_deref()))
            }
        }
    }

    pub fn source_users(&self, source_id: String) -> Result<Vec<SourceUser>, String> {
        let source = given(&source_id, "source")?;
        self.ask(|workspace| workspace.source_users(&source))
            .map(Mirror::mirror)
    }
}
