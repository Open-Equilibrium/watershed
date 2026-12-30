use std::ops::{Deref, Range};

use published::PackError;

const BLOCK: usize = 4_096;

#[derive(Debug, Clone, Default)]
struct Block {
    held: Vec<u8>,
    gone: usize,
}

impl From<Vec<u8>> for Block {
    fn from(held: Vec<u8>) -> Self {
        Self { held, gone: 0 }
    }
}

impl Deref for Block {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.held[self.gone..]
    }
}

impl Block {
    fn splice(&mut self, range: Range<usize>, bytes: &[u8]) -> Option<Self> {
        let (front, back) = (&self[..range.start], &self[range.end..]);
        let over = front.len() + bytes.len() + back.len() > BLOCK;
        let cut_before = front.len() >= back.len();
        if over && cut_before && !front.is_empty() && bytes.len() + back.len() > 0 {
            let rest = [bytes, back].concat();
            self.held.truncate(self.gone + range.start);
            self.give_back();
            return Some(rest.into());
        }
        if over && !cut_before && front.len() + bytes.len() > 0 {
            let start = [front, bytes].concat();
            let mut rest = std::mem::replace(self, start.into());
            rest.gone += range.end;
            rest.give_back();
            return Some(rest);
        }
        let range = self.gone + range.start..self.gone + range.end;
        self.held.splice(range, bytes.iter().copied());
        None
    }

    fn give_back(&mut self) {
        if self.gone > self.held.len() / 4 {
            *self = self.to_vec().into();
        }
        self.held.shrink_to_fit();
    }
}

#[derive(Debug, Clone, Default)]
pub struct RawColumn {
    blocks: Vec<Block>,
    ends: Vec<usize>,
}

impl RawColumn {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load(data: &[u8]) -> Result<Self, PackError> {
        let mut column = Self::new();
        column.splice_slice(0, 0, data);
        Ok(column)
    }

    fn len(&self) -> usize {
        self.ends.last().copied().unwrap_or(0)
    }

    fn find(&self, index: usize) -> (usize, usize) {
        let at = self.ends.partition_point(|end| *end <= index);
        let at = at.min(self.ends.len().saturating_sub(1));
        (at, index - if at == 0 { 0 } else { self.ends[at - 1] })
    }

    pub fn splice<B: AsRef<[u8]>>(
        &mut self,
        index: usize,
        del: usize,
        chunks: impl IntoIterator<Item = B>,
    ) {
        let mut bytes = Vec::new();
        for chunk in chunks {
            bytes.extend_from_slice(chunk.as_ref());
        }
        self.splice_slice(index, del, &bytes);
    }

    pub fn splice_slice(&mut self, index: usize, del: usize, bytes: &[u8]) {
        let end = index.checked_add(del).filter(|end| *end <= self.len());
        assert!(end.is_some(), "splice range out of bounds");
        if del == 0 && bytes.is_empty() {
            return;
        }
        if self.blocks.is_empty() {
            self.blocks.push(Block::default());
        }
        let (at, offset) = self.find(index);
        let here = del.min(self.blocks[at].len() - offset);
        let rest = self.blocks[at].splice(offset..offset + here, bytes);
        let (mut left, mut next) = (del - here, at + 1);
        while let Some(block) = self.blocks.get(next).filter(|it| it.len() <= left) {
            left -= block.len();
            next += 1;
        }
        if left > 0 {
            self.blocks[next].splice(0..left, &[]);
        }
        let last = at + 1 + usize::from(rest.is_some());
        self.blocks.splice(at + 1..next, rest);
        if self.blocks[at].is_empty() {
            self.blocks.remove(at);
        }
        let first = at.saturating_sub(1);
        for at in (first..=last).rev() {
            self.join(at);
        }
        self.ends.truncate(first);
        let mut end = self.len();
        self.ends.extend(self.blocks[first..].iter().map(|block| {
            end += block.len();
            end
        }));
    }

    fn join(&mut self, at: usize) {
        if let [a, b, ..] = &self.blocks[at.min(self.blocks.len())..]
            && a.len().min(b.len()) < BLOCK / 4
            && a.len() + b.len() <= BLOCK
        {
            let next = self.blocks.remove(at + 1);
            self.blocks[at].held.extend_from_slice(&next);
        }
    }

    pub fn iter(&self) -> RawColumnIter<'_> {
        self.iter_at(0)
    }

    pub fn iter_at(&self, pos: usize) -> RawColumnIter<'_> {
        assert!(pos <= self.len(), "iter_at out of bounds");
        let (at, offset) = self.find(pos);
        RawColumnIter {
            blocks: &self.blocks[at..],
            offset,
            pos,
        }
    }

    pub fn save(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len());
        self.save_to(&mut out);
        out
    }

    pub fn save_to(&self, out: &mut Vec<u8>) -> Range<usize> {
        let start = out.len();
        for block in &self.blocks {
            out.extend_from_slice(block);
        }
        start..out.len()
    }
}

#[derive(Debug, Clone, Default)]
pub struct RawColumnIter<'a> {
    blocks: &'a [Block],
    offset: usize,
    pos: usize,
}

impl<'a> RawColumnIter<'a> {
    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn take(&mut self, n: usize) -> &'a [u8] {
        if n == 0 {
            return &[];
        }
        let taken = &self.blocks[0][self.offset..self.offset + n];
        self.seek_to(self.pos + n);
        taken
    }

    pub fn seek_to(&mut self, target: usize) {
        assert!(target >= self.pos, "seek backwards");
        self.offset += target - self.pos;
        self.pos = target;
        while let Some(block) = self.blocks.first().filter(|it| it.len() <= self.offset) {
            self.offset -= block.len();
            self.blocks = &self.blocks[1..];
        }
        assert!(self.offset == 0 || !self.blocks.is_empty(), "seek past end");
    }
}
