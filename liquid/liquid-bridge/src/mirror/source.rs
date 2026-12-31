use std::path::Path;

use liquid_core::{
    Column, Error, ListedFile, Shown, SourceEntry, SourceFile, SourceFileEntry, SourceFilter,
    SourceKind, SourceList, SourceRepository, SourceTab, SourceTabSetup,
};

use super::{Mirror, mirrors, same_fields, same_kinds};
use crate::api::source::{
    BridgeColumn, BridgeFileEntry, BridgeFileView, BridgeListedFile, BridgeRead, BridgeSource,
    BridgeSourceFile, BridgeSourceFilter, BridgeSourceKind, BridgeSourceList,
    BridgeSourceRepository, BridgeSourceTab, BridgeSourceTabSetup,
};

same_kinds! {
    BridgeSourceList = SourceList { PullRequests, Issues, Branches }
}

same_fields! {
    BridgeSourceRepository = SourceRepository { owner, name }
    BridgeSourceFilter = SourceFilter { field, value }
    BridgeSourceTabSetup = SourceTabSetup { filters, sort, hidden, order }
}

mirrors! {
    (tab: SourceTab) -> BridgeSourceTab { id, list, name, setup }
    (entry: SourceFileEntry) -> BridgeFileEntry { name, folder, size, modified }
    (file: ListedFile) -> BridgeListedFile { source, path }
    (column: Column) -> BridgeColumn { id, name, number }
}

impl Mirror<BridgeSource> for SourceEntry {
    fn mirror(self) -> BridgeSource {
        let (kind, repository) = match self.kind {
            SourceKind::File => (BridgeSourceKind::File, None),
            SourceKind::Folder => (BridgeSourceKind::Folder, None),
            SourceKind::Repository { owner, name } => (
                BridgeSourceKind::Repository,
                Some(BridgeSourceRepository { owner, name }),
            ),
        };
        BridgeSource {
            id: self.id.mirror(),
            parent: self.parent.mirror(),
            name: self.name,
            kind,
            repository,
            protected: self.protected,
            gone: self.gone,
        }
    }
}

pub(crate) fn unread(error: &Error) -> Option<BridgeRead> {
    match error {
        Error::NotFound => Some(BridgeRead::Missing),
        Error::TooLarge => Some(BridgeRead::TooLarge),
        Error::WrongKind => Some(BridgeRead::Unreadable),
        _ => None,
    }
}

impl BridgeSourceFile {
    pub(crate) fn unread(read: BridgeRead, path: Option<&Path>) -> Self {
        let path = path.filter(|_| read != BridgeRead::Missing);
        let text = |text: &std::ffi::OsStr| text.to_string_lossy().into_owned();
        Self {
            read,
            name: path.and_then(Path::file_name).map(text).unwrap_or_default(),
            path: path.map(Path::as_os_str).map(text).unwrap_or_default(),
            size: 0,
            modified: None,
            shown: BridgeFileView::Other,
            columns: Vec::new(),
            rows: Vec::new(),
            text: None,
            bytes: None,
        }
    }
}

impl Mirror<BridgeSourceFile> for SourceFile {
    fn mirror(self) -> BridgeSourceFile {
        let file = BridgeSourceFile {
            name: self.name,
            path: self.path,
            size: self.size,
            modified: self.modified,
            ..BridgeSourceFile::unread(BridgeRead::Read, None)
        };
        match self.shown {
            Shown::Table(table) => BridgeSourceFile {
                shown: BridgeFileView::Table,
                columns: table.columns.mirror(),
                rows: table.rows,
                ..file
            },
            Shown::Text(text) => BridgeSourceFile {
                shown: BridgeFileView::Text,
                text: Some(text),
                ..file
            },
            Shown::Image(bytes) => BridgeSourceFile {
                shown: BridgeFileView::Image,
                bytes: Some(bytes),
                ..file
            },
            Shown::Pdf(bytes) => BridgeSourceFile {
                shown: BridgeFileView::Pdf,
                bytes: Some(bytes),
                ..file
            },
            Shown::Other => file,
        }
    }
}
