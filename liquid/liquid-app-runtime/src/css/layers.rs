use super::tokens::{Token, split};
use crate::{MAX_CSS_NESTING, MAX_CSS_RULES};
use std::collections::HashMap;

struct Layer {
    depth: usize,
    inner: Vec<usize>,
}

pub struct Layers {
    all: Vec<Layer>,
    known: HashMap<(usize, String), usize>,
}

impl Default for Layers {
    fn default() -> Self {
        let outer = Layer {
            depth: 0,
            inner: Vec::new(),
        };
        Self {
            all: vec![outer],
            known: HashMap::new(),
        }
    }
}

impl Layers {
    pub fn named(&mut self, within: usize, name: &[Token]) -> Result<usize, String> {
        if name.is_empty() {
            return self.add(within, format!(" {}", self.all.len()));
        }
        split(name, &Token::Delim('.'))
            .into_iter()
            .try_fold(within, |at, part| match part {
                [Token::Ident(part)] => self.add(at, part.clone()),
                _ => Err("@layer takes names, for example @layer base, parts".into()),
            })
    }

    fn add(&mut self, within: usize, name: String) -> Result<usize, String> {
        let (depth, next) = (self.all[within].depth + 1, self.all.len());
        let key = (within, name);
        if let Some(at) = self.known.get(&key) {
            return Ok(*at);
        }
        if depth > MAX_CSS_NESTING {
            return Err(format!("layers nest deeper than {MAX_CSS_NESTING}"));
        }
        if next >= MAX_CSS_RULES {
            return Err(format!("a stylesheet has at most {MAX_CSS_RULES} layers"));
        }
        self.known.insert(key, next);
        self.all[within].inner.push(next);
        self.all.push(Layer {
            depth,
            inner: Vec::new(),
        });
        Ok(next)
    }

    pub fn ranks(&self) -> Vec<u32> {
        let mut ranks = vec![0; self.all.len()];
        self.rank(0, &mut 0, &mut ranks);
        ranks
    }

    fn rank(&self, layer: usize, next: &mut u32, ranks: &mut [u32]) {
        for inner in &self.all[layer].inner {
            self.rank(*inner, next, ranks);
        }
        ranks[layer] = *next;
        *next += 1;
    }
}
