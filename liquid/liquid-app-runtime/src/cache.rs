use crate::{
    AppError,
    transform::{self, Built, Import},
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
        let imports = built.imports.iter().map(|import| import.name.len());
        let retained = imports.map(|bytes| bytes + size_of::<Import>());
        let weight = name.len() + source.len() + built.code.len() + built.map.len();
        let weight = weight + retained.sum::<usize>();
        if let Some((.., old)) = self.entries.remove(name) {
            self.bytes -= old;
        }
        if weight <= self.cap {
            if self.bytes + weight > self.cap {
                self.entries.clear();
                self.bytes = 0;
            }
            self.bytes += weight;
            let entry = (source.to_owned(), built.clone(), weight);
            self.entries.insert(name.to_owned(), entry);
        }
        Ok(built)
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    #[test]
    fn the_build_cache_charges_everything_it_keeps_and_stays_within_its_byte_cap() {
        let size = |name: &str, source: &str| {
            let built = crate::transform::build(name, source).unwrap();
            let imports = built
                .imports
                .iter()
                .map(|import| import.name.len() + size_of::<super::Import>());
            name.len() + source.len() + built.code.len() + built.map.len() + imports.sum::<usize>()
        };
        let a = "import { b } from \"./b\";\nexport const a = b;";
        let (b, c) = ("export const b = 1;", "export const b = 22;");
        let mut cache = super::BuildCache::new(size("a.ts", a) + size("b.ts", c));
        let first = cache.build("a.ts", a).unwrap();
        assert!(Rc::ptr_eq(&first, &cache.build("a.ts", a).unwrap()));
        cache.build("b.ts", b).unwrap();
        assert_eq!(cache.bytes, size("a.ts", a) + size("b.ts", b));
        cache.build("b.ts", c).unwrap();
        assert_eq!(cache.bytes, size("a.ts", a) + size("b.ts", c));
        cache
            .build(
                "huge.ts",
                &format!("export const h = \"{}\";", "x".repeat(cache.cap)),
            )
            .unwrap();
        assert_eq!(
            cache.bytes,
            size("a.ts", a) + size("b.ts", c),
            "a file over the cap is not kept"
        );
        cache.build("d.ts", b).unwrap();
        assert_eq!(cache.bytes, size("d.ts", b), "a full cache starts over");
        assert!(!Rc::ptr_eq(&first, &cache.build("a.ts", a).unwrap()));
    }
}
