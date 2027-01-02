use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use crate::source_file::{FileStamp, SourceTable, read_table};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{Error, SourceId};

#[derive(Default)]
pub(crate) struct FileReads {
    held: HashMap<SourceId, HeldRead>,
    looked_at: Option<HashSet<SourceId>>,
}

struct HeldRead {
    stamp: FileStamp,
    settled: bool,
    refused: Option<Error>,
    table: Option<Arc<SourceTable>>,
    print: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FileState {
    Read(String),
    Unread,
    Gone,
}

fn name_of(path: &Path) -> String {
    let name = path.file_name();
    name.map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl<S: Store> Workspace<S> {
    fn file_read(&mut self, source: &SourceId) -> Result<&mut HeldRead, Error> {
        let path = self.source_root(source)?;
        let files = &mut self.files;
        let looked_at = files.looked_at.as_ref();
        if !looked_at.is_some_and(|sources| sources.contains(source)) {
            if let Some(sources) = &mut files.looked_at {
                sources.insert(source.clone());
            }
            let stamp = FileStamp::of(&path);
            let known = files.held.get(source);
            let stands =
                known.is_some_and(|held| held.settled && Ok(&held.stamp) == stamp.as_ref());
            if !stands {
                files.held.remove(source);
                let stamp = stamp?;
                let read = HeldRead {
                    settled: stamp.is_settled(),
                    stamp,
                    refused: None,
                    table: None,
                    print: None,
                };
                files.held.insert(source.clone(), read);
            }
        }
        let held = files.held.get_mut(source).ok_or(Error::NotFound)?;
        match &held.refused {
            Some(refused) => Err(refused.clone()),
            None => Ok(held),
        }
    }

    pub(crate) fn read_file(
        &mut self,
        source: &SourceId,
        read: fn(&Path) -> Result<SourceTable, Error>,
    ) -> Result<(String, Arc<SourceTable>), Error> {
        let held = self.file_read(source)?;
        let name = name_of(held.stamp.path());
        if let Some(table) = &held.table {
            return Ok((name, Arc::clone(table)));
        }
        match read(held.stamp.path()) {
            Ok(table) => {
                let table = Arc::new(table);
                held.table = Some(Arc::clone(&table));
                Ok((name, table))
            }
            Err(error @ (Error::NotFound | Error::Storage(_))) => {
                self.files.held.remove(source);
                Err(error)
            }
            Err(refused) => {
                held.refused = Some(refused.clone());
                Err(refused)
            }
        }
    }

    pub(crate) fn source_table(
        &mut self,
        source: &SourceId,
    ) -> Result<(String, Arc<SourceTable>), Error> {
        let table = self.read_file(source, read_table);
        self.unread_source |= table.is_err() && self.area_of_source(source) != Err(Error::NotFound);
        table
    }

    fn fingerprint(&mut self, source: &SourceId) -> Result<String, Error> {
        if let Some(print) = &self.file_read(source)?.print {
            return Ok(print.clone());
        }
        let print = self.read_file(source, read_table)?.1.fingerprint();
        if let Some(held) = self.files.held.get_mut(source) {
            held.print = Some(print.clone());
        }
        Ok(print)
    }

    pub(crate) fn file_state(&mut self, source: &SourceId) -> FileState {
        match self.fingerprint(source) {
            Ok(print) => FileState::Read(print),
            Err(_) if self.area_of_source(source) == Err(Error::NotFound) => FileState::Gone,
            Err(_) => FileState::Unread,
        }
    }

    pub(crate) fn at_one_look<T>(&mut self, read: impl FnOnce(&mut Self) -> T) -> T {
        let within = self.files.looked_at.is_some();
        if !within {
            self.files.looked_at = Some(HashSet::new());
        }
        let done = self.on_one_day(read);
        if !within {
            self.files.looked_at = None;
        }
        done
    }

    pub(crate) fn look_again(&mut self, source: &SourceId) {
        self.files.held.remove(source);
    }

    pub fn release_files(&mut self, keep: impl Fn(&SourceId) -> bool) {
        for (source, held) in &mut self.files.held {
            if !keep(source) {
                held.table = None;
            }
        }
    }
}
