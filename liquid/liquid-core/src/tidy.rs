use std::collections::HashSet;

use automerge::{ActorId, AutoCommit};

use crate::model;
use crate::store::{Store, Write};
use crate::{Document, Error, Workspace};

pub struct LooseDocument {
    document: Document,
    chunks: Vec<Vec<u8>>,
    device: ActorId,
}

pub struct PackedDocument {
    document: Document,
    chunks: Vec<Vec<u8>>,
    snapshot: Vec<u8>,
}

impl LooseDocument {
    pub fn packed(self) -> Result<PackedDocument, Error> {
        let mut doc = model::load(&self.chunks.concat(), &self.device)?;
        let snapshot = doc.save();
        let mut read = model::load(&snapshot, &self.device)?;
        let whole = |doc: &mut AutoCommit| -> HashSet<_> {
            let changes = doc.get_changes(&[]);
            changes.iter().map(|change| change.hash()).collect()
        };
        if !doc.get_missing_deps(&[]).is_empty() || whole(&mut doc) != whole(&mut read) {
            return Err(Error::Document("the document does not pack whole".into()));
        }
        Ok(PackedDocument {
            document: self.document,
            chunks: self.chunks,
            snapshot,
        })
    }
}

impl<S: Store> Workspace<S> {
    pub fn loose_documents(&mut self) -> Result<Vec<Document>, Error> {
        self.store.loose()
    }

    pub fn loose_document(&mut self, document: &Document) -> Result<LooseDocument, Error> {
        let chunks = self.store.chunks(document)?;
        if chunks.is_empty() {
            return Err(Error::NotFound);
        }
        Ok(LooseDocument {
            document: document.clone(),
            chunks,
            device: self.device.clone(),
        })
    }

    pub fn replace_packed(&mut self, packed: PackedDocument) -> Result<bool, Error> {
        let PackedDocument {
            document,
            chunks,
            snapshot,
        } = packed;
        let begun = |loaded: &crate::workspace::Loaded| loaded.begun.is_some();
        if self.docs.get(&document).is_some_and(begun) || self.store.chunks(&document)? != chunks {
            return Ok(false);
        }
        let bytes = snapshot.len();
        self.store.migrate(&[Write::Replace {
            document: document.clone(),
            snapshot,
        }])?;
        if let Some(loaded) = self.docs.get_mut(&document) {
            loaded.chunks = 1;
            loaded.bytes = bytes;
        }
        Ok(true)
    }

    pub fn tidy_store(&mut self) -> Result<bool, Error> {
        self.store.tidy()
    }
}
