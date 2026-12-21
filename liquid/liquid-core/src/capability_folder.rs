use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ReadDoc};
use serde::{Deserialize, Serialize};

use crate::capability::{CODES, CapabilityEdit, CapabilityRef, DESCRIPTION, Kind};
use crate::capability_named::Named;
use crate::capability_rules::{check_description, check_line};
use crate::model::{self, KIND, NAME, PAGES};
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::{BlockId, CliId, Created, Error, FolderId, PageId};

const FOLDER: &str = "folder";
const COMMAND: &str = "command";
const SKIPPED_VERSION: &str = "skipped-version";
const MAX_COMMAND: usize = 1024;
const MAX_VERSION: usize = 128;

pub(crate) const CLIS: Named = Named {
    map: "clis",
    word: "CLI",
    most: 256,
};

pub(crate) const FOLDERS: Named = Named {
    map: "folders",
    word: "folder",
    most: 256,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FolderKind {
    Skill,
    McpServer,
    Cli,
}

impl FolderKind {
    fn stored(self) -> &'static str {
        match self {
            Self::Skill => "skill",
            Self::McpServer => "mcp-server",
            Self::Cli => "cli",
        }
    }

    fn read(text: Option<&str>) -> Option<Self> {
        let kinds = [Self::Skill, Self::McpServer, Self::Cli];
        kinds.into_iter().find(|kind| Some(kind.stored()) == text)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FolderItem {
    Skill(PageId),
    Server(BlockId),
    Cli(CliId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityFolder {
    pub id: FolderId,
    pub kind: FolderKind,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliEntry {
    pub id: CliId,
    pub name: String,
    pub command: String,
    pub description: String,
    pub folder: Option<FolderId>,
    pub edited: Option<CapabilityEdit>,
}

pub(crate) fn folder_in(
    live: &[CapabilityFolder],
    entry: &model::Entry,
    kind: FolderKind,
) -> Option<FolderId> {
    let id = entry.get(FOLDER)?;
    let folder = live.iter().find(|folder| folder.id.as_str() == id)?;
    (folder.kind == kind).then(|| folder.id.clone())
}

pub(crate) fn skipped_version(entry: &model::Entry) -> Option<String> {
    entry.get(SKIPPED_VERSION).map(str::to_owned)
}

pub(crate) fn folders(doc: &AutoCommit) -> Vec<CapabilityFolder> {
    let entries = model::sorted(doc, FOLDERS.map).into_iter();
    entries
        .filter_map(|entry| {
            Some(CapabilityFolder {
                id: FolderId::stored(&entry.id),
                kind: FolderKind::read(entry.get(KIND))?,
                name: entry.get(NAME).unwrap_or_default().to_owned(),
            })
        })
        .collect()
}

pub(crate) fn clis(doc: &AutoCommit) -> Vec<CliEntry> {
    let live = folders(doc);
    let text = |entry: &model::Entry, key| entry.get(key).unwrap_or_default().to_owned();
    let entries = model::sorted(doc, CLIS.map).into_iter();
    entries
        .map(|entry| CliEntry {
            id: CliId::stored(&entry.id),
            name: text(&entry, NAME),
            command: text(&entry, COMMAND),
            description: text(&entry, DESCRIPTION),
            folder: folder_in(&live, &entry, FolderKind::Cli),
            edited: None,
        })
        .collect()
}

fn check_cli(command: &str, description: &str) -> Result<(), Error> {
    check_line("A CLI's command", command, MAX_COMMAND)?;
    check_description(description)
}

impl<S: Store> Workspace<S> {
    pub(crate) fn write_new_cli(
        &mut self,
        name: &str,
        command: &str,
        description: &str,
        id: Option<&CliId>,
    ) -> Result<Written, Error> {
        check_cli(command, description)?;
        let id = id.cloned().map_or_else(CliId::new, Ok)?;
        let (doc, mut written) = self.catalog_doc()?;
        let fields = [(COMMAND, command), (DESCRIPTION, description)];
        CLIS.add(doc, id.as_str(), name, &fields)?;
        written.created = Some(Created::Cli(id));
        Ok(written)
    }

    pub(crate) fn write_edit_cli(
        &mut self,
        cli: &CliId,
        name: &str,
        command: &str,
        description: &str,
    ) -> Result<Written, Error> {
        check_cli(command, description)?;
        let (doc, written) = self.catalog_doc()?;
        let entry = CLIS.rename(doc, cli.as_str(), name)?;
        doc.put(&entry, COMMAND, command)?;
        doc.put(&entry, DESCRIPTION, description)?;
        Ok(written)
    }

    pub(crate) fn write_delete_cli(&mut self, cli: &CliId) -> Result<Written, Error> {
        let (doc, written) = self.catalog_doc()?;
        CLIS.delete(doc, cli.as_str())?;
        Ok(written)
    }

    pub(crate) fn write_new_folder(
        &mut self,
        kind: FolderKind,
        name: &str,
        id: Option<&FolderId>,
    ) -> Result<Written, Error> {
        let id = id.cloned().map_or_else(FolderId::new, Ok)?;
        let (doc, mut written) = self.catalog_doc()?;
        FOLDERS.add(doc, id.as_str(), name, &[(KIND, kind.stored())])?;
        written.created = Some(Created::Folder(id));
        Ok(written)
    }

    pub(crate) fn write_rename_folder(
        &mut self,
        folder: &FolderId,
        name: &str,
    ) -> Result<Written, Error> {
        let (doc, written) = self.catalog_doc()?;
        FOLDERS.rename(doc, folder.as_str(), name)?;
        Ok(written)
    }

    pub(crate) fn write_delete_folder(&mut self, folder: &FolderId) -> Result<Written, Error> {
        let (doc, written) = self.catalog_doc()?;
        FOLDERS.delete(doc, folder.as_str())?;
        Ok(written)
    }

    pub(crate) fn write_move_to_folder(
        &mut self,
        item: &FolderItem,
        folder: Option<&FolderId>,
    ) -> Result<Written, Error> {
        let kind = match item {
            FolderItem::Skill(_) => FolderKind::Skill,
            FolderItem::Server(_) => FolderKind::McpServer,
            FolderItem::Cli(_) => FolderKind::Cli,
        };
        let (entry, written) = self.catalog_entry(item)?;
        let (doc, _) = self.catalog_doc()?;
        match folder {
            Some(folder) => {
                let held = FOLDERS.find(doc, folder.as_str())?;
                if model::string(doc, &held, KIND).as_deref() != Some(kind.stored()) {
                    return Err(Error::WrongKind);
                }
                doc.put(&entry, FOLDER, folder.as_str())?;
            }
            None if doc.get(&entry, FOLDER)?.is_some() => doc.delete(&entry, FOLDER)?,
            None => {}
        }
        Ok(written)
    }

    pub(crate) fn write_skip_version(
        &mut self,
        server: &BlockId,
        version: &str,
    ) -> Result<Written, Error> {
        check_line("A version", version, MAX_VERSION)?;
        let (entry, written) = self.catalog_entry(&FolderItem::Server(server.clone()))?;
        let (doc, _) = self.catalog_doc()?;
        doc.put(&entry, SKIPPED_VERSION, version)?;
        Ok(written)
    }

    fn catalog_entry(&mut self, item: &FolderItem) -> Result<(ObjId, Written), Error> {
        let (item, map, kind) = match item {
            FolderItem::Skill(page) => (CapabilityRef::Page(page.clone()), PAGES, Kind::Skill),
            FolderItem::Server(code) => (CapabilityRef::Code(code.clone()), CODES, Kind::McpServer),
            FolderItem::Cli(cli) => {
                let (doc, written) = self.catalog_doc()?;
                return Ok((CLIS.find(doc, cli.as_str())?, written));
            }
        };
        if self.content()?.find(&item)?.kind != kind {
            return Err(Error::WrongKind);
        }
        let (doc, written) = self.catalog_doc()?;
        let entry = model::live(doc, map, item.as_str()).ok_or(Error::NotFound)?;
        Ok((entry, written))
    }
}
