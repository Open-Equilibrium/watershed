use std::collections::{HashMap, HashSet};

use crate::{
    Action, ActionId, AttachmentId, Document, Error, Found, IndexEntry, IndexMatch, IndexWrite,
    PageId, SourceId,
};

pub struct Commit<'a> {
    pub action: &'a Action,
    pub writes: Vec<Write>,
    pub index: Vec<IndexWrite>,
    pub redact: Vec<Action>,
}

#[derive(Clone)]
pub enum Write {
    Append {
        document: Document,
        chunk: Vec<u8>,
    },
    Replace {
        document: Document,
        snapshot: Vec<u8>,
    },
    Remove {
        document: Document,
    },
    Forget {
        attachment: AttachmentId,
    },
    Remember {
        key: String,
        value: Option<String>,
    },
    Keep {
        kind: KeptKind,
        id: String,
        value: Option<String>,
    },
}

impl Write {
    pub(crate) fn keeps_run(&self) -> bool {
        matches!(self, Self::Keep { kind, .. } if *kind == KeptKind::Run)
    }

    pub fn document(&self) -> Option<&Document> {
        match self {
            Self::Append { document, .. }
            | Self::Replace { document, .. }
            | Self::Remove { document } => Some(document),
            Self::Forget { .. } | Self::Remember { .. } | Self::Keep { .. } => None,
        }
    }
}

pub const MAX_KEPT_ROWS: usize = 100_000;
pub const MAX_ARMED: usize = 10_000;
const MAX_HOST_LINKS: usize = 1_000;
pub(crate) const MAX_KEPT_ROUTINES: usize = 1_000;

stored_words::stored_words! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum KeptKind {
        Start = "start",
        Run = "run",
        Assigned = "assigned",
        Armed = "armed",
        Clock = "clock",
        Allowed = "allowed",
        Replica = "replica",
        Chosen = "chosen",
        Link = "link",
        Known = "known",
        Value = "value",
        Typing = "typing",
        Routine = "routine",
        Refused = "refused",
        Favorite = "favorite",
    }
}

impl KeptKind {
    fn room(self) -> Room {
        match self {
            Self::Start | Self::Run | Self::Assigned => Room {
                kinds: &[Self::Start, Self::Run, Self::Assigned],
                most: MAX_KEPT_ROWS,
                of: "waiting or assigned rows",
            },
            Self::Clock => Room {
                kinds: &[Self::Clock],
                most: MAX_ARMED,
                of: "Automation clocks",
            },
            Self::Armed => Room {
                kinds: &[Self::Armed],
                most: MAX_ARMED,
                of: "Automations that start agents",
            },
            Self::Allowed => Room {
                kinds: &[Self::Allowed],
                most: usize::MAX,
                of: "schedules switched on before",
            },
            Self::Replica => Room {
                kinds: &[Self::Replica],
                most: 1,
                of: "identities",
            },
            Self::Chosen => Room {
                kinds: &[Self::Chosen],
                most: MAX_ARMED,
                of: "Automations with access on an agent host",
            },
            Self::Link => Room {
                kinds: &[Self::Link],
                most: MAX_HOST_LINKS,
                of: "linked agent hosts",
            },
            Self::Known => Room {
                kinds: &[Self::Known],
                most: 1,
                of: "known agents",
            },
            Self::Value => Room {
                kinds: &[Self::Value],
                most: usize::MAX,
                of: "Values over files",
            },
            Self::Typing => Room {
                kinds: &[Self::Typing],
                most: 1,
                of: "text in typing",
            },
            Self::Routine => Room {
                kinds: &[Self::Routine],
                most: MAX_KEPT_ROUTINES,
                of: "routine requests",
            },
            Self::Refused => Room {
                kinds: &[Self::Refused],
                most: MAX_KEPT_ROWS,
                of: "declined routine requests",
            },
            Self::Favorite => Room {
                kinds: &[Self::Favorite],
                most: 1_000,
                of: "Favorites",
            },
        }
    }
}

struct Room {
    kinds: &'static [KeptKind],
    most: usize,
    of: &'static str,
}

pub fn check_kept(
    writes: &[Write],
    mut count: impl FnMut(KeptKind) -> Result<usize, Error>,
    mut held: impl FnMut(KeptKind, &str) -> Result<bool, Error>,
) -> Result<(), Error> {
    let mut left = HashMap::new();
    for write in writes {
        if let Write::Keep { kind, id, value } = write {
            left.insert((*kind, id.as_str()), value.is_some());
        }
    }
    let mut change: HashMap<KeptKind, (usize, usize)> = HashMap::new();
    for ((kind, id), stays) in left {
        let (added, removed) = change.entry(kind.room().kinds[0]).or_default();
        match (held(kind, id)?, stays) {
            (false, true) => *added += 1,
            (true, false) => *removed += 1,
            _ => {}
        }
    }
    for (kind, (added, removed)) in change {
        if added <= removed {
            continue;
        }
        let room = kind.room();
        let mut total = added - removed;
        for kind in room.kinds {
            total += count(*kind)?;
        }
        if total > room.most {
            let full = format!("this device has no room for more {}", room.of);
            return Err(Error::Refused(full));
        }
    }
    Ok(())
}

pub const LOOSE_CHUNKS: usize = 50;
pub const MAX_LOOSE_BYTES: usize = 1024 * 1024;

pub trait Store {
    fn staged(&self) -> bool {
        false
    }
    fn stored_pages(&mut self) -> Result<Vec<PageId>, Error>;
    fn chunks(&mut self, document: &Document) -> Result<Vec<Vec<u8>>, Error>;
    fn commit(&mut self, commit: &Commit<'_>) -> Result<(), Error>;
    fn begin_trial(&mut self) -> Result<(), Error>;
    fn end_trial(&mut self, keeps: bool) -> Result<(), Error>;
    fn clear_log(&mut self) -> Result<(), Error>;
    fn write_indexed(&mut self, writes: &[Write], index: &[IndexWrite]) -> Result<(), Error>;
    fn migrate(&mut self, writes: &[Write]) -> Result<(), Error> {
        self.write_indexed(writes, &[])
    }
    fn replace(
        &mut self,
        document: &Document,
        chunks: &[Vec<u8>],
        snapshot: Vec<u8>,
    ) -> Result<Option<usize>, Error>;
    fn loose(&mut self) -> Result<Vec<Document>, Error>;
    fn tidy(&mut self) -> Result<bool, Error>;
    fn history(&mut self, before: Option<&ActionId>, limit: usize) -> Result<Vec<Action>, Error>;
    fn action(&mut self, id: &ActionId) -> Result<Option<Action>, Error>;
    fn actions(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error>;
    fn targeting(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error>;
    fn review_ids(&mut self) -> Result<Vec<ActionId>, Error>;
    fn history_of(
        &mut self,
        documents: &[Document],
        before: Option<&ActionId>,
        limit: usize,
    ) -> Result<Vec<Action>, Error>;
    fn newest_of(
        &mut self,
        documents: &[Document],
        before: &ActionId,
    ) -> Result<Vec<(Document, Action)>, Error> {
        let mut newest = Vec::new();
        for document in documents {
            let found = self.history_of(std::slice::from_ref(document), Some(before), 1)?;
            newest.extend(found.into_iter().map(|action| (document.clone(), action)));
        }
        Ok(newest)
    }
    fn history_strict(
        &mut self,
        documents: Option<&[Document]>,
        before: Option<&ActionId>,
        limit: usize,
    ) -> Result<Vec<Action>, Error>;
    fn unreadable_after(&mut self, actions: &[ActionId]) -> Result<bool, Error>;
    fn put_part(&mut self, upload: &str, index: u64, bytes: &[u8]) -> Result<(), Error>;
    fn finish_upload(
        &mut self,
        upload: &str,
        attachment: &AttachmentId,
        size: u64,
        parts: u64,
    ) -> Result<(), Error>;
    fn discard_upload(&mut self, upload: &str) -> Result<(), Error>;
    fn forget(&mut self, attachment: &AttachmentId) -> Result<(), Error>;
    fn attachment_size(&mut self, attachment: &AttachmentId) -> Result<Option<u64>, Error>;
    fn part(&mut self, attachment: &AttachmentId, index: u64) -> Result<Option<Vec<u8>>, Error>;
    fn remembered(&mut self, key: &str) -> Result<Option<String>, Error>;
    fn remembered_under(&mut self, prefix: &str) -> Result<Vec<(String, String)>, Error>;
    fn remember(&mut self, key: &str, value: Option<&str>, most: usize) -> Result<(), Error>;
    fn kept(&mut self, kind: KeptKind, id: &str) -> Result<Option<String>, Error>;
    fn kept_under(&mut self, kind: KeptKind, prefix: &str) -> Result<Vec<(String, String)>, Error>;
    fn keeps_under(&mut self, kind: KeptKind, prefix: &str) -> Result<bool, Error>;
    fn source_path(&mut self, source: &SourceId) -> Result<Option<String>, Error>;
    fn locate(&mut self, source: &SourceId, path: &str) -> Result<(), Error>;
    fn read_through(&mut self, source: &SourceId) -> Result<Option<String>, Error>;
    fn set_read_through(&mut self, source: &SourceId, host: Option<&str>) -> Result<(), Error>;
    fn index(&mut self, writes: &[IndexWrite], version: Option<u32>) -> Result<(), Error>;
    fn index_version(&mut self) -> Result<u32, Error>;
    fn indexed(&mut self, found: Found, id: &str) -> Result<Vec<(String, String)>, Error>;
    fn indexed_of(&mut self, found: Found) -> Result<Vec<(String, Option<PageId>)>, Error>;
    fn matched(
        &mut self,
        words: &[String],
        kinds: &[Found],
        limit: usize,
    ) -> Result<Vec<(Found, IndexMatch)>, Error>;
    fn every_match(&mut self, words: &[String], found: Found) -> Result<Vec<IndexMatch>, Error>;
    fn excerpt(
        &mut self,
        words: &[String],
        found: Found,
        texts: &[(String, String)],
    ) -> Result<Option<String>, Error>;

    fn matched_text(
        &mut self,
        words: &[String],
        found: Found,
        id: &str,
    ) -> Result<Option<String>, Error> {
        let texts = self.indexed(found, id)?;
        self.excerpt(words, found, &texts)
    }
}

#[derive(Clone, Default)]
pub struct MemoryStore {
    chunks: HashMap<Document, Vec<Vec<u8>>>,
    actions: Vec<Action>,
    reviews: Vec<(ActionId, bool)>,
    uploads: HashMap<String, Vec<Vec<u8>>>,
    attachments: HashMap<AttachmentId, (u64, Vec<Vec<u8>>)>,
    device: Vec<(String, String)>,
    kept: HashMap<(KeptKind, String), (usize, String)>,
    kept_last: usize,
    sources: HashMap<SourceId, String>,
    hosts: HashMap<SourceId, String>,
    search: Vec<(Found, String, IndexEntry)>,
    version: u32,
    before: Option<Box<MemoryStore>>,
}

impl MemoryStore {
    pub fn holding(documents: Vec<(Document, Vec<u8>)>) -> Self {
        Self {
            chunks: documents
                .into_iter()
                .map(|(document, bytes)| (document, vec![bytes]))
                .collect(),
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(crate) fn drop_index(&mut self) {
        self.search.clear();
        self.version = 0;
    }

    #[cfg(test)]
    pub(crate) fn index_entries(&self) -> Vec<String> {
        let mut entries: Vec<String> = self
            .search
            .iter()
            .map(|(found, id, entry)| format!("{} {id} {entry:?}", found.word()))
            .collect();
        entries.sort();
        entries
    }

    #[cfg(test)]
    pub(crate) fn spoil(&mut self, document: &Document) {
        self.chunks
            .insert(document.clone(), vec![b"spoiled".to_vec()]);
    }

    fn write_chunks(&mut self, writes: &[Write]) -> Result<(), Error> {
        check_kept(
            writes,
            |kind| Ok(self.kept.keys().filter(|(known, _)| *known == kind).count()),
            |kind, id| Ok(self.kept.contains_key(&(kind, id.to_string()))),
        )?;
        for write in writes {
            match write {
                Write::Append { document, chunk } => {
                    self.chunks
                        .entry(document.clone())
                        .or_default()
                        .push(chunk.clone());
                }
                Write::Replace { document, snapshot } => {
                    self.chunks.insert(document.clone(), vec![snapshot.clone()]);
                }
                Write::Remove { document } => {
                    self.chunks.remove(document);
                    if let Document::Source(source) = document {
                        self.sources.remove(source);
                        self.hosts.remove(source);
                    }
                }
                Write::Forget { attachment } => {
                    self.forget(attachment)?;
                }
                Write::Remember { key, value } => {
                    self.remember(key, value.as_deref(), crate::MAX_DEVICE_VALUES)?;
                }
                Write::Keep { kind, id, value } => {
                    let place = (*kind, id.clone());
                    if let Some(value) = value {
                        self.kept_last += 1;
                        let fresh = (self.kept_last, String::new());
                        self.kept.entry(place).or_insert(fresh).1 = value.clone();
                    } else {
                        self.kept.remove(&place);
                    }
                }
            }
        }
        Ok(())
    }

    fn older(
        &self,
        before: Option<&ActionId>,
        limit: usize,
        keep: impl Fn(&Action) -> bool,
    ) -> Result<Vec<Action>, Error> {
        let end = match before {
            None => self.actions.len(),
            Some(id) => self
                .actions
                .iter()
                .position(|action| &action.id == id)
                .ok_or(Error::NotFound)?,
        };
        let actions = self.actions[..end]
            .iter()
            .rev()
            .filter(|action| keep(action))
            .take(limit);
        Ok(actions.cloned().collect())
    }

    fn write_index(&mut self, writes: &[IndexWrite]) {
        for write in writes {
            self.search
                .retain(|(found, id, _)| (*found, id.as_str()) != (write.found, write.id.as_str()));
            if let Some(entry) = &write.entry {
                self.search
                    .push((write.found, write.id.clone(), entry.clone()));
            }
        }
    }
}

fn targeting(actions: &[Action], ids: &[ActionId]) -> Vec<Action> {
    let mut reached: HashSet<&ActionId> = ids.iter().collect();
    let mut found = Vec::new();
    for action in actions {
        if crate::targets(action).iter().any(|id| reached.contains(id)) {
            reached.insert(&action.id);
            found.push(action.clone());
        }
    }
    found.reverse();
    found
}

impl Store for MemoryStore {
    fn stored_pages(&mut self) -> Result<Vec<PageId>, Error> {
        Ok(self
            .chunks
            .keys()
            .filter_map(|doc| match doc {
                Document::Page(page) => Some(page.clone()),
                _ => None,
            })
            .collect())
    }

    fn chunks(&mut self, document: &Document) -> Result<Vec<Vec<u8>>, Error> {
        Ok(self.chunks.get(document).cloned().unwrap_or_default())
    }

    fn commit(&mut self, commit: &Commit<'_>) -> Result<(), Error> {
        if self.actions.iter().any(|kept| kept.id == commit.action.id) {
            let twice = "an Action with this id is stored already";
            return Err(Error::Storage(twice.into()));
        }
        self.write_chunks(&commit.writes)?;
        for redacted in &commit.redact {
            if let Some(kept) = self.actions.iter_mut().find(|kept| kept.id == redacted.id) {
                *kept = redacted.clone();
            }
        }
        let settled: Vec<&ActionId> = crate::settled(commit.action, &commit.redact).collect();
        self.reviews.retain(|(id, _)| !settled.contains(&id));
        self.actions.push(commit.action.clone());
        let actions = &self.actions;
        let load =
            |id: &ActionId| Ok::<_, Error>(actions.iter().find(|action| action.id == *id).cloned());
        let reverting = crate::reverting(commit.action, load, |ids| Ok(targeting(actions, ids)))?;
        for (id, hidden) in reverting {
            if let Some(entry) = self.reviews.iter_mut().find(|(pending, _)| *pending == id) {
                entry.1 = hidden;
            }
        }
        if crate::reviewable(commit.action) {
            self.reviews.push((commit.action.id.clone(), false));
        }
        self.write_index(&commit.index);
        Ok(())
    }

    fn begin_trial(&mut self) -> Result<(), Error> {
        self.before = Some(Box::new(self.clone()));
        Ok(())
    }

    fn end_trial(&mut self, keeps: bool) -> Result<(), Error> {
        if let Some(before) = self.before.take().filter(|_| !keeps) {
            *self = *before;
        }
        Ok(())
    }

    fn clear_log(&mut self) -> Result<(), Error> {
        Ok(())
    }

    fn write_indexed(&mut self, writes: &[Write], index: &[IndexWrite]) -> Result<(), Error> {
        self.write_chunks(writes)?;
        self.write_index(index);
        Ok(())
    }

    fn replace(
        &mut self,
        document: &Document,
        chunks: &[Vec<u8>],
        snapshot: Vec<u8>,
    ) -> Result<Option<usize>, Error> {
        let stored = self.chunks.get_mut(document);
        let Some(stored) = stored.filter(|stored| !chunks.is_empty() && stored.starts_with(chunks))
        else {
            return Ok(None);
        };
        stored.splice(..chunks.len(), [snapshot]);
        Ok(Some(stored.len() - 1))
    }

    fn loose(&mut self) -> Result<Vec<Document>, Error> {
        let loose = self.chunks.iter().filter(|(_, chunks)| {
            let bytes: usize = chunks.iter().map(Vec::len).sum();
            chunks.len() > LOOSE_CHUNKS
                && bytes > chunks[0].len() / 4 * 5
                && bytes <= MAX_LOOSE_BYTES
        });
        Ok(loose.map(|(document, _)| document.clone()).collect())
    }

    fn tidy(&mut self) -> Result<bool, Error> {
        Ok(false)
    }

    fn review_ids(&mut self) -> Result<Vec<ActionId>, Error> {
        Ok(self
            .reviews
            .iter()
            .rev()
            .filter(|(_, hidden)| !hidden)
            .map(|(id, _)| id.clone())
            .collect())
    }

    fn actions(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        self.older(None, usize::MAX, |action| ids.contains(&action.id))
    }

    fn targeting(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        Ok(targeting(&self.actions, ids))
    }

    fn action(&mut self, id: &ActionId) -> Result<Option<Action>, Error> {
        Ok(self.actions.iter().find(|action| action.id == *id).cloned())
    }

    fn history(&mut self, before: Option<&ActionId>, limit: usize) -> Result<Vec<Action>, Error> {
        self.older(before, limit, |_| true)
    }

    fn history_of(
        &mut self,
        documents: &[Document],
        before: Option<&ActionId>,
        limit: usize,
    ) -> Result<Vec<Action>, Error> {
        self.older(before, limit, |action| {
            action
                .changes
                .iter()
                .any(|(document, _)| documents.contains(document))
        })
    }

    fn history_strict(
        &mut self,
        documents: Option<&[Document]>,
        before: Option<&ActionId>,
        limit: usize,
    ) -> Result<Vec<Action>, Error> {
        match documents {
            None => self.history(before, limit),
            Some(documents) => self.history_of(documents, before, limit),
        }
    }

    fn unreadable_after(&mut self, _: &[ActionId]) -> Result<bool, Error> {
        Ok(false)
    }

    fn put_part(&mut self, upload: &str, index: u64, bytes: &[u8]) -> Result<(), Error> {
        let parts = self.uploads.entry(upload.to_string()).or_default();
        if index != parts.len() as u64 {
            return Err(Error::Storage(format!("part {index} out of order")));
        }
        parts.push(bytes.to_vec());
        Ok(())
    }

    fn finish_upload(
        &mut self,
        upload: &str,
        attachment: &AttachmentId,
        size: u64,
        parts: u64,
    ) -> Result<(), Error> {
        let kept = self.uploads.get(upload).map_or(0, Vec::len);
        if kept as u64 != parts {
            return Err(Error::Storage(format!(
                "the upload has {kept} of its {parts} parts"
            )));
        }
        let kept = self.uploads.remove(upload).unwrap_or_default();
        self.attachments
            .entry(attachment.clone())
            .or_insert((size, kept));
        Ok(())
    }

    fn discard_upload(&mut self, upload: &str) -> Result<(), Error> {
        self.uploads.remove(upload);
        Ok(())
    }

    fn forget(&mut self, attachment: &AttachmentId) -> Result<(), Error> {
        self.attachments.remove(attachment);
        Ok(())
    }

    fn attachment_size(&mut self, attachment: &AttachmentId) -> Result<Option<u64>, Error> {
        Ok(self.attachments.get(attachment).map(|(size, _)| *size))
    }

    fn part(&mut self, attachment: &AttachmentId, index: u64) -> Result<Option<Vec<u8>>, Error> {
        Ok(self
            .attachments
            .get(attachment)
            .and_then(|(_, parts)| parts.get(usize::try_from(index).ok()?).cloned()))
    }

    fn remembered(&mut self, key: &str) -> Result<Option<String>, Error> {
        Ok(self
            .device
            .iter()
            .find(|(kept, _)| kept == key)
            .map(|(_, value)| value.clone()))
    }

    fn remembered_under(&mut self, prefix: &str) -> Result<Vec<(String, String)>, Error> {
        let kept = self
            .device
            .iter()
            .filter(|(key, _)| key.starts_with(prefix));
        Ok(kept.cloned().collect())
    }

    fn remember(&mut self, key: &str, value: Option<&str>, most: usize) -> Result<(), Error> {
        self.device.retain(|(kept, _)| kept != key);
        if let Some(value) = value {
            let over = (self.device.len() + 1).saturating_sub(most);
            self.device.drain(..over.min(self.device.len()));
            if most > 0 {
                self.device.push((key.to_string(), value.to_string()));
            }
        }
        Ok(())
    }

    fn kept(&mut self, kind: KeptKind, id: &str) -> Result<Option<String>, Error> {
        let kept = self.kept.get(&(kind, id.to_string()));
        Ok(kept.map(|(_, value)| value.clone()))
    }

    fn kept_under(&mut self, kind: KeptKind, prefix: &str) -> Result<Vec<(String, String)>, Error> {
        let under = |(known, id): &(KeptKind, String)| *known == kind && id.starts_with(prefix);
        let mut found: Vec<_> = self.kept.iter().filter(|(key, _)| under(key)).collect();
        found.sort_by_key(|(_, (at, _))| *at);
        let pairs = found.into_iter();
        Ok(pairs
            .map(|((_, id), (_, value))| (id.clone(), value.clone()))
            .collect())
    }

    fn keeps_under(&mut self, kind: KeptKind, prefix: &str) -> Result<bool, Error> {
        let mut kept = self.kept.keys();
        Ok(kept.any(|(known, id)| *known == kind && id.starts_with(prefix)))
    }

    fn source_path(&mut self, source: &SourceId) -> Result<Option<String>, Error> {
        Ok(self.sources.get(source).cloned())
    }

    fn locate(&mut self, source: &SourceId, path: &str) -> Result<(), Error> {
        self.sources.insert(source.clone(), path.to_string());
        Ok(())
    }

    fn read_through(&mut self, source: &SourceId) -> Result<Option<String>, Error> {
        Ok(self.hosts.get(source).cloned())
    }

    fn set_read_through(&mut self, source: &SourceId, host: Option<&str>) -> Result<(), Error> {
        match host {
            Some(host) => self.hosts.insert(source.clone(), host.to_string()),
            None => self.hosts.remove(source),
        };
        Ok(())
    }

    fn index(&mut self, writes: &[IndexWrite], version: Option<u32>) -> Result<(), Error> {
        self.write_index(writes);
        if let Some(version) = version {
            self.version = version;
        }
        Ok(())
    }

    fn index_version(&mut self) -> Result<u32, Error> {
        Ok(self.version)
    }

    fn indexed(&mut self, found: Found, id: &str) -> Result<Vec<(String, String)>, Error> {
        Ok(self
            .search
            .iter()
            .filter(|(kind, row, _)| *kind == found && crate::search::is_chunk_of(row, id))
            .map(|(_, row, entry)| (row.clone(), entry.text.clone()))
            .collect())
    }

    fn indexed_of(&mut self, found: Found) -> Result<Vec<(String, Option<PageId>)>, Error> {
        Ok(self
            .search
            .iter()
            .filter(|(kind, _, _)| *kind == found)
            .map(|(_, id, entry)| (id.clone(), entry.page.clone()))
            .collect())
    }

    fn matched(
        &mut self,
        words: &[String],
        kinds: &[Found],
        limit: usize,
    ) -> Result<Vec<(Found, IndexMatch)>, Error> {
        let mut hits = Vec::new();
        for found in kinds {
            let here = self.every_match(words, *found)?.into_iter().take(limit);
            hits.extend(here.map(|hit| (*found, hit)));
        }
        Ok(hits)
    }

    fn every_match(&mut self, words: &[String], found: Found) -> Result<Vec<IndexMatch>, Error> {
        let mut sections: Vec<(String, Vec<&IndexEntry>)> = Vec::new();
        let mut at = HashMap::new();
        for (kind, id, entry) in &self.search {
            if *kind != found {
                continue;
            }
            let block = crate::search::block_of(id);
            let slot = *at.entry(block.to_string()).or_insert_with(|| {
                sections.push((block.to_string(), Vec::new()));
                sections.len() - 1
            });
            sections[slot].1.push(entry);
        }
        Ok(sections
            .into_iter()
            .filter(|(_, chunks)| {
                words.iter().all(|word| {
                    chunks.iter().any(|entry| {
                        crate::search::matches(std::slice::from_ref(word), &entry.text)
                    })
                })
            })
            .filter_map(|(id, chunks)| {
                let entry = chunks.first()?;
                Some(IndexMatch {
                    id,
                    page: entry.page.clone(),
                    table: entry.table.clone(),
                })
            })
            .collect())
    }

    fn excerpt(
        &mut self,
        words: &[String],
        _found: Found,
        texts: &[(String, String)],
    ) -> Result<Option<String>, Error> {
        let holds = |text: &str| {
            let mut words = words.iter();
            words.any(|word| crate::search::matches(std::slice::from_ref(word), text))
        };
        let held = texts.iter().map(|(_, text)| text).find(|text| holds(text));
        Ok(held.cloned())
    }
}
