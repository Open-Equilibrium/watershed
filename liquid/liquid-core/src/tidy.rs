use std::collections::HashSet;

use automerge::{ActorId, AutoCommit};

use crate::model;
use crate::store::{MAX_LOOSE_BYTES, Store};
use crate::workspace::Loaded;
use crate::workspace_commit::COMPACT_AFTER;
use crate::{Document, Error, Workspace};

pub const BIG_LOOSE_CHUNKS: usize = COMPACT_AFTER / 2;

pub struct LooseDocument {
    document: Document,
    chunks: Vec<Vec<u8>>,
    held: Option<AutoCommit>,
    device: ActorId,
}

pub struct PackedDocument {
    document: Document,
    chunks: Vec<Vec<u8>>,
    snapshot: Vec<u8>,
}

impl LooseDocument {
    pub fn packed_while(self, goes_on: impl Fn() -> bool) -> Result<Option<PackedDocument>, Error> {
        let whole = |doc: &mut AutoCommit| -> HashSet<_> {
            let changes = doc.get_changes(&[]);
            changes.iter().map(|change| change.hash()).collect()
        };
        let (snapshot, complete, changes) = {
            let mut doc = match self.held {
                Some(held) => held,
                None => model::load(&self.chunks.concat(), &self.device)?,
            };
            let complete = doc.get_missing_deps(&[]).is_empty();
            if !goes_on() {
                return Ok(None);
            }
            let snapshot = doc.save();
            if !goes_on() {
                return Ok(None);
            }
            (snapshot, complete, whole(&mut doc))
        };
        if !goes_on() {
            return Ok(None);
        }
        let mut again = model::load(&snapshot, &self.device)?;
        if !goes_on() {
            return Ok(None);
        }
        if !complete || changes != whole(&mut again) {
            return Err(Error::Document("the document does not pack whole".into()));
        }
        Ok(Some(PackedDocument {
            document: self.document,
            chunks: self.chunks,
            snapshot,
        }))
    }

    pub fn packed(self) -> Result<PackedDocument, Error> {
        self.packed_while(|| true)
            .map(|packed| packed.expect("nothing stops it"))
    }
}

impl Loaded {
    pub(crate) fn is_big(&self) -> bool {
        self.bytes > MAX_LOOSE_BYTES
    }

    pub(crate) fn reads_slowly(&self) -> bool {
        self.is_big() && (self.chunks > BIG_LOOSE_CHUNKS || self.slow) && self.rests()
    }

    fn is_as_stored(&self) -> bool {
        self.added.is_empty() && !self.follows.holds_unstored()
    }

    pub(crate) fn packs_in_the_edit(&self) -> bool {
        let most = COMPACT_AFTER * (1 + self.bytes / MAX_LOOSE_BYTES);
        self.chunks >= most && self.bytes - self.packed > self.packed
    }
}

impl<S: Store> Workspace<S> {
    pub fn loose_documents(&mut self) -> Result<Vec<Document>, Error> {
        let left = self
            .unpacked
            .iter()
            .filter(|document| self.is_left(document));
        let documents = self.docs.keys().filter(|document| !self.is_left(document));
        let big = documents.filter(|document| self.big_and_loose(document).is_some());
        let mut loose: Vec<Document> = left.chain(big).cloned().collect();
        loose.extend(self.store.loose()?);
        Ok(loose)
    }

    fn is_typed(&self, document: &Document) -> bool {
        let typed = self.typing.as_ref().map(|open| &open.page);
        matches!(document, Document::Page(page) if Some(page) == typed)
    }

    fn is_left(&self, document: &Document) -> bool {
        let loaded = self.docs.get(document);
        self.unpacked.contains(document)
            && loaded.is_none_or(Loaded::reads_slowly)
            && !self.is_typed(document)
    }

    fn big_and_loose(&self, document: &Document) -> Option<&Loaded> {
        self.docs.get(document).filter(|loaded| {
            loaded.reads_slowly()
                && loaded.is_as_stored()
                && (loaded.slow
                    || loaded.bytes > loaded.packed / 4 * 5
                    || self.unpacked.contains(document))
                && !self.is_typed(document)
        })
    }

    pub fn loose_document(&mut self, document: &Document) -> Result<LooseDocument, Error> {
        let chunks = self.store.chunks(document)?;
        let held = self.big_and_loose(document);
        let held = held.map(|loaded| loaded.doc.clone());
        let left = self.is_left(document);
        self.unpacked.remove(document);
        let bytes: usize = chunks.iter().map(Vec::len).sum();
        if chunks.is_empty() || !left && held.is_none() && bytes > MAX_LOOSE_BYTES {
            return Err(Error::NotFound);
        }
        Ok(LooseDocument {
            document: document.clone(),
            chunks,
            held,
            device: self.device.clone(),
        })
    }

    pub fn replace_packed(&mut self, packed: PackedDocument) -> Result<bool, Error> {
        let PackedDocument {
            document,
            chunks,
            snapshot,
        } = packed;
        let begun = |loaded: &Loaded| loaded.chunks == 0;
        let bytes = snapshot.len();
        if self.docs.get(&document).is_some_and(begun) {
            return Ok(false);
        }
        let Some(later) = self.store.replace(&document, &chunks, snapshot)? else {
            return Ok(false);
        };
        if later <= BIG_LOOSE_CHUNKS {
            self.unpacked.remove(&document);
        }
        if let Some(loaded) = self.docs.get_mut(&document) {
            let was: usize = chunks.iter().map(Vec::len).sum();
            loaded.has_packed(bytes, later, loaded.bytes - was);
        }
        Ok(true)
    }

    pub fn tidy_store(&mut self) -> Result<bool, Error> {
        self.store.tidy()
    }
}
