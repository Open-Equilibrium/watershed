use liquid_core::{
    Action, ActionId, AttachmentId, Commit, Document, Error, Found, IndexMatch, IndexWrite,
    KeptKind, MemoryStore, PageId, SourceId, Store, Write,
};
use liquid_storage::Sqlite;

pub(crate) enum Replica {
    Disk(Box<Sqlite>),
    Preparing(Box<crate::stage::Stage>),
    Version(Box<MemoryStore>),
    Closed,
    #[cfg(test)]
    Failing(Box<Sqlite>, std::sync::Arc<std::sync::Mutex<Fails>>),
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Fails {
    Nothing,
    PageWrites,
    NextWrite,
    EveryWrite,
    Draft,
    RoutineOnceWritten,
    Routine,
}

fn closed() -> Error {
    Error::Storage("the Liquid replica is closed".into())
}

#[cfg(test)]
fn unless(
    fails: &std::sync::Mutex<Fails>,
    writes: &[Write],
    write: impl FnOnce() -> Result<(), Error>,
) -> Result<(), Error> {
    let of_a_page = |write: &Write| {
        matches!(
            write,
            Write::Append {
                document: Document::Page(_),
                ..
            }
        )
    };
    let mut fails = fails.lock().unwrap();
    let failed = match *fails {
        Fails::Nothing | Fails::Draft | Fails::RoutineOnceWritten | Fails::Routine => false,
        Fails::PageWrites => writes.iter().any(of_a_page),
        Fails::NextWrite | Fails::EveryWrite => true,
    };
    if *fails == Fails::NextWrite {
        *fails = Fails::Nothing;
    }
    if *fails == Fails::RoutineOnceWritten {
        *fails = Fails::Routine;
    }
    if failed {
        return Err(Error::Storage("the disk is full".into()));
    }
    write()
}

macro_rules! each {
    ($self:ident, $store:ident => $call:expr) => {
        match $self {
            Replica::Disk($store) => $call,
            Replica::Version($store) => $call,
            Replica::Preparing(_) => Err(Error::NotAllowed),
            Replica::Closed => Err(closed()),
            #[cfg(test)]
            Replica::Failing($store, _) => $call,
        }
    };
}

macro_rules! read {
    ($self:ident, $store:ident => $call:expr) => {
        if let Replica::Preparing(work) = $self {
            work.read(true, |$store| $call)
        } else {
            each!($self, $store => $call)
        }
    };
}

impl Replica {
    fn lists(&mut self) {
        if let Self::Preparing(work) = self {
            work.listed = true;
        }
    }
}

impl Store for Replica {
    fn staged(&self) -> bool {
        matches!(self, Self::Preparing(_))
    }
    fn stored_pages(&mut self) -> Result<Vec<PageId>, Error> {
        self.lists();
        read!(self, store => store.stored_pages())
    }

    fn chunks(&mut self, document: &Document) -> Result<Vec<Vec<u8>>, Error> {
        if let Self::Preparing(work) = self {
            work.read.insert(document.clone());
            return work.read(work.touches(document), |db| db.chunks(document));
        }
        each!(self, store => store.chunks(document))
    }

    fn commit(&mut self, commit: &Commit<'_>) -> Result<(), Error> {
        match self {
            Self::Preparing(work) => {
                if commit.redact.is_empty() {
                    work.add(Some(commit.action), &commit.writes, &commit.index)
                } else {
                    Err(Error::NotAllowed)
                }
            }
            Self::Disk(store) => store.commit(commit),
            #[cfg(test)]
            Self::Failing(store, fails) => unless(fails, &commit.writes, || store.commit(commit)),
            Self::Version(_) => Err(Error::NotAllowed),
            Self::Closed => Err(closed()),
        }
    }

    fn begin_trial(&mut self) -> Result<(), Error> {
        if let Self::Preparing(work) = self {
            return work.begin();
        }
        each!(self, store => store.begin_trial())
    }

    fn end_trial(&mut self, keeps: bool) -> Result<(), Error> {
        if let Self::Preparing(work) = self {
            return work.end(keeps);
        }
        each!(self, store => store.end_trial(keeps))
    }

    fn clear_log(&mut self) -> Result<(), Error> {
        each!(self, store => store.clear_log())
    }

    fn write_indexed(&mut self, writes: &[Write], index: &[IndexWrite]) -> Result<(), Error> {
        match self {
            Self::Preparing(work) => work.add(None, writes, index),
            Self::Disk(store) => store.write_indexed(writes, index),
            #[cfg(test)]
            Self::Failing(store, fails) => {
                unless(fails, writes, || store.write_indexed(writes, index))
            }
            Self::Version(_) => Err(Error::NotAllowed),
            Self::Closed => Err(closed()),
        }
    }

    fn replace(
        &mut self,
        document: &Document,
        chunks: &[Vec<u8>],
        snapshot: Vec<u8>,
    ) -> Result<Option<usize>, Error> {
        match self {
            Self::Preparing(_) => Ok(None),
            Self::Disk(store) => store.replace(document, chunks, snapshot),
            #[cfg(test)]
            Self::Failing(store, _) => store.replace(document, chunks, snapshot),
            Self::Version(_) => Ok(None),
            Self::Closed => Err(closed()),
        }
    }

    fn loose(&mut self) -> Result<Vec<Document>, Error> {
        read!(self, store => store.loose())
    }

    fn tidy(&mut self) -> Result<bool, Error> {
        match self {
            Self::Preparing(_) => Ok(false),
            Self::Disk(store) => store.tidy(),
            #[cfg(test)]
            Self::Failing(store, _) => store.tidy(),
            Self::Version(_) => Ok(false),
            Self::Closed => Err(closed()),
        }
    }

    fn history(&mut self, before: Option<&ActionId>, limit: usize) -> Result<Vec<Action>, Error> {
        read!(self, store => store.history(before, limit))
    }

    fn action(&mut self, id: &ActionId) -> Result<Option<Action>, Error> {
        read!(self, store => store.action(id))
    }

    fn actions(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        if let Self::Preparing(work) = self {
            return work.actions(ids);
        }
        each!(self, store => store.actions(ids))
    }

    fn targeting(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        read!(self, store => store.targeting(ids))
    }

    fn review_ids(&mut self) -> Result<Vec<ActionId>, Error> {
        read!(self, store => store.review_ids())
    }

    fn history_of(
        &mut self,
        documents: &[Document],
        before: Option<&ActionId>,
        limit: usize,
    ) -> Result<Vec<Action>, Error> {
        if let Self::Preparing(work) = self {
            work.read.extend(documents.iter().cloned());
        }
        read!(self, store => store.history_of(documents, before, limit))
    }

    fn newest_of(
        &mut self,
        documents: &[Document],
        before: &ActionId,
    ) -> Result<Vec<(Document, Action)>, Error> {
        if let Self::Preparing(work) = self {
            work.read.extend(documents.iter().cloned());
        }
        read!(self, store => store.newest_of(documents, before))
    }

    fn history_strict(
        &mut self,
        documents: Option<&[Document]>,
        before: Option<&ActionId>,
        limit: usize,
    ) -> Result<Vec<Action>, Error> {
        if let Self::Preparing(work) = self {
            work.listed |= documents.is_none();
            work.read.extend(documents.into_iter().flatten().cloned());
        }
        read!(self, store => store.history_strict(documents, before, limit))
    }

    fn unreadable_after(&mut self, actions: &[ActionId]) -> Result<bool, Error> {
        read!(self, store => store.unreadable_after(actions))
    }

    fn put_part(&mut self, upload: &str, index: u64, bytes: &[u8]) -> Result<(), Error> {
        each!(self, store => store.put_part(upload, index, bytes))
    }

    fn finish_upload(
        &mut self,
        upload: &str,
        attachment: &AttachmentId,
        size: u64,
        parts: u64,
    ) -> Result<(), Error> {
        each!(self, store => store.finish_upload(upload, attachment, size, parts))
    }

    fn discard_upload(&mut self, upload: &str) -> Result<(), Error> {
        each!(self, store => store.discard_upload(upload))
    }

    fn forget(&mut self, attachment: &AttachmentId) -> Result<(), Error> {
        each!(self, store => store.forget(attachment))
    }

    fn attachment_size(&mut self, attachment: &AttachmentId) -> Result<Option<u64>, Error> {
        read!(self, store => store.attachment_size(attachment))
    }

    fn part(&mut self, attachment: &AttachmentId, index: u64) -> Result<Option<Vec<u8>>, Error> {
        read!(self, store => store.part(attachment, index))
    }

    fn remembered(&mut self, key: &str) -> Result<Option<String>, Error> {
        read!(self, store => store.remembered(key))
    }

    fn remembered_under(&mut self, prefix: &str) -> Result<Vec<(String, String)>, Error> {
        read!(self, store => store.remembered_under(prefix))
    }

    fn remember(&mut self, key: &str, value: Option<&str>, most: usize) -> Result<(), Error> {
        each!(self, store => store.remember(key, value, most))
    }

    fn kept(&mut self, kind: KeptKind, id: &str) -> Result<Option<String>, Error> {
        #[cfg(test)]
        if let Self::Failing(_, fails) = self
            && matches!(
                (kind, *fails.lock().unwrap()),
                (KeptKind::Typing, Fails::Draft) | (KeptKind::Routine, Fails::Routine)
            )
        {
            return Err(Error::Storage("the disk cannot be read".into()));
        }
        if let Self::Preparing(work) = self {
            return work.kept(kind, id);
        }
        each!(self, store => store.kept(kind, id))
    }

    fn kept_under(&mut self, kind: KeptKind, prefix: &str) -> Result<Vec<(String, String)>, Error> {
        if let Self::Preparing(work) = self {
            return work.read(work.matches(kind, prefix), |db| db.kept_under(kind, prefix));
        }
        each!(self, store => store.kept_under(kind, prefix))
    }

    fn keeps_under(&mut self, kind: KeptKind, prefix: &str) -> Result<bool, Error> {
        if let Self::Preparing(work) = self {
            return work.read(work.matches(kind, prefix), |db| {
                db.keeps_under(kind, prefix)
            });
        }
        each!(self, store => store.keeps_under(kind, prefix))
    }

    fn source_path(&mut self, source: &SourceId) -> Result<Option<String>, Error> {
        read!(self, store => store.source_path(source))
    }

    fn locate(&mut self, source: &SourceId, path: &str) -> Result<(), Error> {
        each!(self, store => store.locate(source, path))
    }

    fn read_through(&mut self, source: &SourceId) -> Result<Option<String>, Error> {
        read!(self, store => store.read_through(source))
    }

    fn set_read_through(&mut self, source: &SourceId, host: Option<&str>) -> Result<(), Error> {
        each!(self, store => store.set_read_through(source, host))
    }

    fn index(&mut self, writes: &[IndexWrite], version: Option<u32>) -> Result<(), Error> {
        each!(self, store => store.index(writes, version))
    }

    fn index_version(&mut self) -> Result<u32, Error> {
        if let Self::Preparing(work) = self {
            return work.read(false, |db| db.index_version());
        }
        each!(self, store => store.index_version())
    }

    fn indexed(&mut self, found: Found, id: &str) -> Result<Vec<(String, String)>, Error> {
        if found != Found::Row {
            self.lists();
        }
        if let Self::Preparing(work) = self {
            return work.read_index(found, |db| db.indexed(found, id));
        }
        each!(self, store => store.indexed(found, id))
    }

    fn indexed_of(&mut self, found: Found) -> Result<Vec<(String, Option<PageId>)>, Error> {
        self.lists();
        if let Self::Preparing(work) = self {
            return work.read_index(found, |db| db.indexed_of(found));
        }
        each!(self, store => store.indexed_of(found))
    }

    fn matched(
        &mut self,
        words: &[String],
        kinds: &[Found],
        limit: usize,
    ) -> Result<Vec<(Found, IndexMatch)>, Error> {
        self.lists();
        read!(self, store => store.matched(words, kinds, limit))
    }

    fn every_match(&mut self, words: &[String], found: Found) -> Result<Vec<IndexMatch>, Error> {
        self.lists();
        if let Self::Preparing(work) = self {
            return work.read_index(found, |db| db.every_match(words, found));
        }
        each!(self, store => store.every_match(words, found))
    }

    fn excerpt(
        &mut self,
        words: &[String],
        found: Found,
        texts: &[(String, String)],
    ) -> Result<Option<String>, Error> {
        self.lists();
        read!(self, store => store.excerpt(words, found, texts))
    }
}
