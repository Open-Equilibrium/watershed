use super::tokens::{Token, split};
use crate::MAX_CSS_RULES;

pub struct Layers {
    known: Vec<Vec<String>>,
}

impl Default for Layers {
    fn default() -> Self {
        Self {
            known: vec![Vec::new()],
        }
    }
}

impl Layers {
    pub fn named(&mut self, within: usize, name: &[Token]) -> Result<usize, String> {
        let mut path = self.known[within].clone();
        if name.is_empty() {
            path.push(format!(" {}", self.known.len()));
            return self.add(path);
        }
        let mut at = within;
        for part in split(name, &Token::Delim('.')) {
            let [Token::Ident(part)] = part else {
                return Err("@layer takes names, for example @layer base, parts".into());
            };
            path.push(part.clone());
            at = self.add(path.clone())?;
        }
        Ok(at)
    }

    fn add(&mut self, path: Vec<String>) -> Result<usize, String> {
        if let Some(at) = self.known.iter().position(|known| *known == path) {
            return Ok(at);
        }
        if self.known.len() >= MAX_CSS_RULES {
            return Err(format!("a stylesheet has at most {MAX_CSS_RULES} layers"));
        }
        self.known.push(path);
        Ok(self.known.len() - 1)
    }

    pub fn ranks(&self) -> Vec<u32> {
        let place = |path: &[String]| {
            let at = self.known.iter().position(|known| known.as_slice() == path);
            at.unwrap_or(usize::MAX)
        };
        let keys: Vec<Vec<usize>> = self
            .known
            .iter()
            .map(|path| {
                let steps = (1..=path.len()).map(|end| place(&path[..end]));
                steps.chain([usize::MAX]).collect()
            })
            .collect();
        let mut order: Vec<usize> = (0..keys.len()).collect();
        order.sort_by(|a, b| keys[*a].cmp(&keys[*b]));
        let mut ranks = vec![0; keys.len()];
        for (rank, layer) in (0_u32..).zip(order) {
            ranks[layer] = rank;
        }
        ranks
    }
}
