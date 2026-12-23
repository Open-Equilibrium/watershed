use super::media::Screen;
use super::open::Terms;
use super::tokens::{Token, split};
use crate::{MAX_CSS_NESTING, MAX_CSS_RULES};
use std::collections::HashMap;

#[derive(Debug)]
struct Layer {
    depth: usize,
    within: usize,
    is_sure: bool,
}

#[derive(Debug)]
pub struct Layers {
    all: Vec<Layer>,
    named: Vec<(usize, Terms)>,
    known: HashMap<(usize, String), usize>,
}

impl Default for Layers {
    fn default() -> Self {
        let outer = Layer {
            depth: 0,
            within: 0,
            is_sure: true,
        };
        Self {
            all: vec![outer],
            named: Vec::new(),
            known: HashMap::new(),
        }
    }
}

impl Layers {
    pub fn named(&mut self, terms: &Terms, name: &[Token]) -> Result<usize, String> {
        if name.is_empty() {
            return self.add(terms, terms.layer, format!(" {}", self.all.len()));
        }
        split(name, &Token::Delim('.'))
            .into_iter()
            .try_fold(terms.layer, |at, part| match part {
                [Token::Ident(part)] => self.add(terms, at, part.clone()),
                _ => Err("@layer takes names, for example @layer base, parts".into()),
            })
    }

    fn add(&mut self, terms: &Terms, within: usize, name: String) -> Result<usize, String> {
        let (depth, next) = (self.all[within].depth + 1, self.all.len());
        let key = (within, name);
        let known = self.known.get(&key).copied();
        if let Some(at) = known.filter(|at| self.all[*at].is_sure) {
            return Ok(at);
        }
        if self.named.len() >= MAX_CSS_RULES {
            return Err(format!("a stylesheet has at most {MAX_CSS_RULES} layers"));
        }
        let is_sure = !terms.is_conditional();
        self.named.push((known.unwrap_or(next), terms.clone()));
        if let Some(at) = known {
            self.all[at].is_sure = is_sure;
            return Ok(at);
        }
        if depth > MAX_CSS_NESTING {
            return Err(format!("layers nest deeper than {MAX_CSS_NESTING}"));
        }
        self.known.insert(key, next);
        self.all.push(Layer {
            depth,
            within,
            is_sure,
        });
        Ok(next)
    }

    pub fn ranks(&self, screen: Screen) -> Vec<u32> {
        let mut inner = vec![Vec::new(); self.all.len()];
        let mut seen = vec![false; self.all.len()];
        let (open, shut): (Vec<_>, Vec<_>) =
            self.named.iter().partition(|(_, terms)| terms.hold(screen));
        for (layer, _) in open.into_iter().chain(shut) {
            if !std::mem::replace(&mut seen[*layer], true) {
                inner[self.all[*layer].within].push(*layer);
            }
        }
        let mut ranks = vec![0; self.all.len()];
        rank(&inner, 0, &mut 0, &mut ranks);
        ranks
    }
}

fn rank(inner: &[Vec<usize>], layer: usize, next: &mut u32, ranks: &mut [u32]) {
    for held in &inner[layer] {
        rank(inner, *held, next, ranks);
    }
    ranks[layer] = *next;
    *next += 1;
}
