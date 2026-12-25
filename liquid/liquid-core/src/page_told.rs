use std::collections::{BTreeMap, BTreeSet};

use crate::calculation::Used;
use crate::page_template::fixed_id;
use crate::section_value::{Known, Turned};
use crate::store::Store;
use crate::workspace::{Loaded, Workspace};
use crate::{BlockId, Changed, Document, Error, PageId};

pub type Heard = BTreeMap<PageId, BTreeSet<BlockId>>;

fn all_of(page: &PageId, blocks: &BTreeSet<BlockId>) -> Vec<Changed> {
    let blocks = blocks.iter().cloned();
    let blocks = blocks.map(|block| Changed::Block(page.clone(), block));
    std::iter::once(Changed::Views(page.clone()))
        .chain(blocks)
        .collect()
}

fn page_in(change: &Changed) -> Option<&PageId> {
    match change {
        Changed::Views(page) | Changed::Block(page, _) => Some(page),
        _ => None,
    }
}

impl<S: Store> Workspace<S> {
    pub fn changed_on_shown(&mut self, heard: &Heard, changed: &[Changed]) -> Vec<Changed> {
        let mut told = Vec::new();
        for (page, blocks) in heard {
            let more = self.changed_on(page, blocks, changed);
            told.extend(more.unwrap_or_else(|_| all_of(page, blocks)));
        }
        told.retain(|more| !changed.contains(more));
        told
    }

    fn changed_on(
        &mut self,
        page: &PageId,
        blocks: &BTreeSet<BlockId>,
        changed: &[Changed],
    ) -> Result<Vec<Changed>, Error> {
        let mut found = self.changed_with_template(page, blocks, changed)?;
        let document = Document::Page(page.clone());
        let holds_none = |loaded: &Loaded| loaded.follows.valued.is_empty();
        if found.is_empty() && self.docs.get(&document).is_some_and(holds_none)
            || !self.only_shown(page)?
        {
            return Ok(found);
        }
        let Some(loaded) = self.docs.get_mut(&document) else {
            return Ok(found);
        };
        let turned = Turned::of(&[changed, &found].concat());
        for (block, reads) in &mut loaded.follows.valued {
            if turned.turns(&(page.clone(), block.clone()), reads.as_ref()) {
                *reads = None;
                let told = Changed::Block(page.clone(), block.clone());
                if !found.contains(&told) {
                    found.push(told);
                }
            }
        }
        Ok(found)
    }

    fn changed_with_template(
        &mut self,
        page: &PageId,
        blocks: &BTreeSet<BlockId>,
        changed: &[Changed],
    ) -> Result<Vec<Changed>, Error> {
        let every = changed.contains(&Changed::Templates);
        if !every && !changed.iter().any(|change| page_in(change).is_some())
            || self.row_of(page)?.is_none()
        {
            return Ok(Vec::new());
        }
        if every {
            return Ok(all_of(page, blocks));
        }
        let Some(template) = self.template_on(page)? else {
            return Ok(Vec::new());
        };
        if changed.contains(&Changed::Views(template.clone())) {
            return Ok(all_of(page, blocks));
        }
        let shown = changed.iter().filter_map(|change| match change {
            Changed::Block(on, block) if *on == template => {
                let shown = BlockId::stored(&fixed_id(page, block.as_str()));
                Some(Changed::Block(page.clone(), shown))
            }
            _ => None,
        });
        Ok(shown.collect())
    }

    pub(crate) fn changed_for_readers(
        &mut self,
        known: &[Known],
        changed: Option<&[Changed]>,
    ) -> Result<Vec<Changed>, Error> {
        let mut read = Heard::new();
        for used in known.iter().flat_map(Known::reads) {
            if let Used::Block(page, block) = used {
                read.entry(page.clone()).or_default().insert(block.clone());
            }
        }
        if read.is_empty() {
            return Ok(Vec::new());
        }
        let Some(changed) = changed else {
            let mut told = Vec::new();
            for (page, blocks) in &read {
                self.follow_anew(page);
                if self.only_shown(page).unwrap_or(true) {
                    told.extend(all_of(page, blocks));
                }
            }
            return Ok(told);
        };
        let mut on_template = changed.contains(&Changed::Templates);
        let pages: BTreeSet<&PageId> = changed.iter().filter_map(page_in).collect();
        for page in pages {
            on_template = on_template
                || match self.template_of(page) {
                    Ok(template) => template.as_ref() == Some(page),
                    Err(Error::NotFound) => false,
                    Err(error) => return Err(error),
                };
        }
        let mut told = Vec::new();
        for (page, blocks) in read.iter().filter(|_| on_template) {
            let more = self.changed_with_template(page, blocks, changed);
            let more = more.unwrap_or_else(|_| all_of(page, blocks));
            if !more.is_empty() {
                self.follow_anew(page);
            }
            told.extend(more);
        }
        Ok(told)
    }
}
