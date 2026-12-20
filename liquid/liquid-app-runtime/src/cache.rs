use crate::{
    AppError,
    transform::{self, Built},
};
use std::{collections::HashMap, rc::Rc};

pub struct BuildCache {
    cap: usize,
    bytes: usize,
    entries: HashMap<String, (String, Rc<Built>, usize)>,
}

impl BuildCache {
    pub fn new(cap: usize) -> Self {
        Self {
            cap,
            bytes: 0,
            entries: HashMap::new(),
        }
    }

    pub fn build(&mut self, name: &str, source: &str) -> Result<Rc<Built>, AppError> {
        if let Some((held, built, _)) = self.entries.get(name)
            && held == source
        {
            return Ok(built.clone());
        }
        let built = Rc::new(transform::build(name, source)?);
        let weight = name.len() + source.len() + built.code.len() + built.map.len();
        if let Some((.., old)) = self.entries.remove(name) {
            self.bytes -= old;
        }
        if self.bytes + weight > self.cap {
            self.entries.clear();
            self.bytes = 0;
        }
        if weight <= self.cap {
            self.bytes += weight;
            let entry = (source.to_owned(), built.clone(), weight);
            self.entries.insert(name.to_owned(), entry);
        }
        Ok(built)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_build_cache_reuses_unchanged_files_and_stays_within_its_byte_cap() {
        let mut cache = super::BuildCache::new(4_000);
        let mut build = |name: &str, source: &str| cache.build(name, source).unwrap();
        let first = build("a.ts", "export const a = 1;");
        assert!(std::rc::Rc::ptr_eq(
            &first,
            &build("a.ts", "export const a = 1;")
        ));
        for index in 0..100 {
            build(
                &format!("f{index}.ts"),
                &"export const a = 1;\n".repeat(index % 9),
            );
        }
        assert!(cache.bytes <= 4_000 && !cache.entries.is_empty());
    }
}
