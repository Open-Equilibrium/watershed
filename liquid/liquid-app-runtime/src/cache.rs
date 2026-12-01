use crate::Built;
use sha2::{Digest, Sha256};
use std::{collections::VecDeque, rc::Rc};

pub type Key = [u8; 32];

pub fn key(name: &str, source: &str) -> Key {
    let mut hash = Sha256::new();
    hash.update((name.len() as u64).to_be_bytes());
    hash.update(name.as_bytes());
    hash.update(source.as_bytes());
    hash.finalize().into()
}

pub struct BuildCache {
    cap: usize,
    bytes: usize,
    entries: VecDeque<(Key, usize, Rc<Built>)>,
}

impl BuildCache {
    pub fn new(cap: usize) -> Self {
        Self {
            cap,
            bytes: 0,
            entries: VecDeque::new(),
        }
    }

    pub fn get(&mut self, key: &Key) -> Option<Rc<Built>> {
        let index = self.entries.iter().position(|(entry, _, _)| entry == key)?;
        let entry = self.entries.remove(index)?;
        let value = entry.2.clone();
        self.entries.push_back(entry);
        Some(value)
    }

    pub fn insert(&mut self, key: Key, value: Built) -> Rc<Built> {
        let weight = value.weight();
        let value = Rc::new(value);
        if weight > self.cap {
            return value;
        }
        if let Some(index) = self.entries.iter().position(|(entry, _, _)| *entry == key)
            && let Some((_, old, _)) = self.entries.remove(index)
        {
            self.bytes -= old;
        }
        while self.bytes + weight > self.cap {
            match self.entries.pop_front() {
                Some((_, evicted, _)) => self.bytes -= evicted,
                None => break,
            }
        }
        self.entries.push_back((key, weight, value.clone()));
        self.bytes += weight;
        value
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }
}
