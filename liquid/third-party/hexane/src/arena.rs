//! Not part of the published crate: see ADR-0409 in this repository.
//!
//! The bytes of one [`RawColumn`](crate::RawColumn) slab. A split copies the
//! shorter side only, so cutting pieces off the front of a large slab does
//! not copy the large rest each time.

use crate::column::splice_bytes;
use std::ops::Deref;

#[derive(Debug, Clone, Default)]
pub(crate) struct Arena {
    held: Vec<u8>,
    /// Bytes at the front of `held` that belong to the slab no more: at
    /// most a quarter of it.
    gone: usize,
}

impl From<Vec<u8>> for Arena {
    fn from(held: Vec<u8>) -> Self {
        Self { held, gone: 0 }
    }
}

impl Deref for Arena {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.held[self.gone..]
    }
}

impl Arena {
    pub(crate) fn extend_from_slice(&mut self, bytes: &[u8]) {
        self.held.extend_from_slice(bytes);
    }

    pub(crate) fn splice(&mut self, index: usize, del: usize, bytes: &[u8]) {
        splice_bytes(&mut self.held, self.gone + index, del, bytes);
    }

    pub(crate) fn truncate(&mut self, len: usize) {
        self.held.truncate(self.gone + len);
    }

    pub(crate) fn shrink_to(&mut self, len: usize) {
        self.held.shrink_to(self.gone + len);
    }

    pub(crate) fn split_off(&mut self, at: usize) -> Self {
        if at >= self.len() - at {
            return self.held.split_off(self.gone + at).into();
        }
        let front = self[..at].to_vec().into();
        let mut rest = std::mem::replace(self, front);
        rest.gone += at;
        if rest.gone > rest.held.len() / 4 {
            rest = rest.to_vec().into();
        }
        rest
    }
}
