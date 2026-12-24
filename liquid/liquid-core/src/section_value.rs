use std::collections::{BTreeSet, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT, ReadDoc, ScalarValueRef, ValueRef};

use crate::calculation::{self, Used, used_key, used_of};
use crate::model;
use crate::order::Order;
use crate::section::{self, ValueRun};
use crate::store::{Store, Write};
use crate::workspace::{Workspace, Written};
use crate::workspace_index::unindexed;
use crate::{
    BlockId, BlockKind, Changed, Document, Error, Found, IndexWrite, PageId, Paragraph, TextMark,
};

pub(crate) const REGISTRY: &str = "section-values";
const EMPTY: &str = "–";
const NO_READS: &str = "-";
pub(crate) const MAX_VALUES: usize = 200;

#[cfg(test)]
thread_local! {
    pub(crate) static RECALCULATED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn shown(text: String) -> String {
    if text.is_empty() { EMPTY.into() } else { text }
}

fn key(page: &PageId, block: &BlockId) -> String {
    format!("{page}:{block}")
}

fn parse(key: &str) -> Option<(PageId, BlockId)> {
    let (page, block) = key.split_once(':')?;
    Some((PageId::parse(page)?, BlockId::parse(block)?))
}

fn encode(reads: &BTreeSet<Used>) -> String {
    if reads.is_empty() {
        return NO_READS.into();
    }
    reads.iter().map(used_key).collect::<Vec<_>>().join(" ")
}

fn decode(text: &str) -> Option<Vec<Used>> {
    match text {
        "" => None,
        NO_READS => Some(Vec::new()),
        _ => text.split(' ').map(used_of).collect(),
    }
}

struct Known {
    page: PageId,
    block: BlockId,
    reads: Option<Vec<Used>>,
}

fn runs_of(doc: &AutoCommit, block: &BlockId) -> Result<Vec<ValueRun>, Error> {
    let text = model::section_object(doc, block.as_str()).ok_or(Error::NotFound)?;
    section::value_runs(doc, &text)
}

fn shown_section(doc: &AutoCommit, block: &BlockId) -> bool {
    Order::read(doc)
        .window(0, usize::MAX)
        .iter()
        .any(|view| view.kind == BlockKind::Section && view.block == *block)
}

impl<S: Store> Workspace<S> {
    fn page_runs(&mut self, page: &PageId, block: &BlockId) -> Result<Vec<ValueRun>, Error> {
        let doc = self.doc(&Document::Page(page.clone()))?;
        let runs = runs_of(doc, block)?;
        if runs.is_empty() || !shown_section(doc, block) {
            return Ok(Vec::new());
        }
        Ok(runs)
    }

    fn known(&mut self) -> Result<Vec<Known>, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let Some(map) = model::child(workspace, &ROOT, REGISTRY) else {
            return Ok(Vec::new());
        };
        let mut known = Vec::new();
        for item in workspace.map_range(&map, ..) {
            let Some((page, block)) = parse(&item.key) else {
                continue;
            };
            let reads = match item.value {
                ValueRef::Scalar(ScalarValueRef::Str(text)) => decode(&text),
                _ => None,
            };
            known.push(Known { page, block, reads });
        }
        Ok(known)
    }

    fn shown_values(&mut self, page: &PageId) -> Result<Vec<(PageId, BlockId)>, Error> {
        let doc = match self.doc(&Document::Page(page.clone())) {
            Ok(doc) => doc,
            Err(Error::NotFound) => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut found = Vec::new();
        for view in Order::read(doc).window(0, usize::MAX) {
            if view.kind == BlockKind::Section && !runs_of(doc, &view.block)?.is_empty() {
                found.push((page.clone(), view.block.clone()));
            }
        }
        Ok(found)
    }

    fn dirty(
        &mut self,
        known: &[Known],
        touched: &[Document],
        changed: Option<&[Changed]>,
    ) -> Result<BTreeSet<(PageId, BlockId)>, Error> {
        let every = known
            .iter()
            .map(|known| (known.page.clone(), known.block.clone()));
        let Some(changed) = changed else {
            let mut dirty: BTreeSet<_> = every.collect();
            for document in touched {
                if let Document::Page(page) = document {
                    dirty.extend(self.shown_values(page)?);
                }
            }
            return Ok(dirty);
        };
        if changed.is_empty() {
            return Ok(BTreeSet::new());
        }
        let mut dirty = BTreeSet::new();
        let mut objects = HashSet::new();
        let mut structure = false;
        for change in changed {
            match change {
                Changed::Block(page, block) => {
                    dirty.insert((page.clone(), block.clone()));
                    objects.insert(Used::Block(page.clone(), block.clone()));
                }
                Changed::Table(table) => {
                    objects.insert(Used::Table(table.clone()));
                }
                Changed::Views(page) => dirty.extend(
                    known
                        .iter()
                        .filter(|known| known.page == *page)
                        .map(|known| (known.page.clone(), known.block.clone())),
                ),
                Changed::Pages(_) | Changed::Areas => structure = true,
                _ => {}
            }
        }
        if structure {
            dirty.extend(every);
        } else {
            dirty.extend(
                known
                    .iter()
                    .filter(|known| {
                        known
                            .reads
                            .as_ref()
                            .is_none_or(|reads| reads.iter().any(|used| objects.contains(used)))
                    })
                    .map(|known| (known.page.clone(), known.block.clone())),
            );
        }
        Ok(dirty)
    }

    fn register(
        &mut self,
        page: &PageId,
        block: &BlockId,
        reads: &BTreeSet<Used>,
    ) -> Result<bool, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let map = model::top(workspace, REGISTRY)?;
        let known = key(page, block);
        let encoded = encode(reads);
        let stored = workspace
            .get(&map, known.as_str())?
            .and_then(|(value, _)| value.as_str().map(str::to_string));
        if stored.as_deref() == Some(encoded.as_str()) {
            return Ok(false);
        }
        workspace.put(&map, known.as_str(), encoded)?;
        Ok(true)
    }

    fn unregister(&mut self, page: &PageId, block: &BlockId) -> Result<bool, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let Some(map) = model::child(workspace, &ROOT, REGISTRY) else {
            return Ok(false);
        };
        let known = key(page, block);
        if workspace.get(&map, known.as_str())?.is_none() {
            return Ok(false);
        }
        workspace.delete(&map, known.as_str())?;
        Ok(true)
    }

    fn evaluate_runs(&mut self, page: &PageId, runs: &[ValueRun]) -> (Vec<String>, BTreeSet<Used>) {
        let mut reads = BTreeSet::new();
        let mut texts = Vec::with_capacity(runs.len());
        for run in runs {
            let (value, run_reads) = calculation::evaluate_uses(self, &run.formula, Some(page));
            reads.extend(run_reads);
            texts.push(shown(value.to_string()));
        }
        (texts, reads)
    }

    pub(crate) fn show_values(&mut self, page: &PageId, section: &mut [Paragraph]) {
        let runs = section.iter_mut().flat_map(|paragraph| &mut paragraph.runs);
        for mark in runs.flat_map(|run| &mut run.marks) {
            if let TextMark::Value {
                formula,
                shown: now,
            } = mark
            {
                let (value, _) = calculation::evaluate_uses(self, formula, Some(page));
                *now = shown(value.to_string());
            }
        }
    }

    pub(crate) fn values_turned(
        &mut self,
        page: &PageId,
        blocks: &BTreeSet<BlockId>,
        changed: &[Changed],
    ) -> Result<Vec<BlockId>, Error> {
        let mut known = Vec::new();
        for block in blocks {
            let runs = self.page_runs(page, block)?;
            known.push(Known {
                page: page.clone(),
                block: block.clone(),
                reads: Some(self.evaluate_runs(page, &runs).1.into_iter().collect()),
            });
        }
        let mut dirty = self.dirty(&known, &[], Some(changed))?;
        dirty.retain(|(on, block)| on == page && blocks.contains(block));
        Ok(dirty.into_iter().map(|(_, block)| block).collect())
    }

    pub(crate) fn register_section(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<bool, Error> {
        let runs = self.page_runs(page, block)?;
        if runs.is_empty() {
            return self.unregister(page, block);
        }
        let (_, reads) = self.evaluate_runs(page, &runs);
        self.register(page, block, &reads)
    }

    pub(crate) fn migrate_values(&mut self) -> Result<bool, Error> {
        let mut pages = Vec::new();
        for area in self.all_areas()? {
            for page in self.pages(&area.id)? {
                pages.push(page.id);
            }
        }
        let tables = self.migrate_each(&pages, Self::migrate_tables);
        let sections = self.migrate_each(&pages, Self::migrate_sections);
        let rows = self.pages_beside_the_live(&mut pages)?;
        let entries = self.migrate_each(&pages, Self::migrate_entries);
        Ok(tables && sections && rows && entries)
    }

    fn pages_beside_the_live(&mut self, pages: &mut Vec<PageId>) -> Result<bool, Error> {
        for area in self.all_areas()? {
            let doc = self.doc(&Document::Area(area.id))?;
            for (page, _, deleted) in model::placements(doc, model::PAGES) {
                let page = PageId::stored(&page);
                let document = Document::Page(page.clone());
                if deleted && !self.store.chunks(&document)?.is_empty() {
                    pages.push(page);
                }
            }
        }
        let mut complete = true;
        let doc = self.doc(&Document::Workspace)?;
        for (table, _, deleted) in model::placements(doc, model::TABLES) {
            let table = BlockId::stored(&table);
            let held = self.visiting(Document::Table(table.clone()), |w| {
                let gone = w.documents_of_gone_rows(&table)?.into_iter();
                let mut held: Vec<PageId> = gone
                    .filter_map(|document| match document {
                        Document::Page(page) => Some(page),
                        _ => None,
                    })
                    .collect();
                if !deleted {
                    held.extend(w.written_row_pages(&table)?);
                }
                Ok(held)
            });
            match held {
                Ok(held) => pages.extend(held),
                Err(Error::NotFound) if deleted => {}
                Err(_) => complete = false,
            }
        }
        Ok(complete)
    }

    fn migrate_each(
        &mut self,
        pages: &[PageId],
        pass: fn(&mut Self, &PageId) -> Result<(), Error>,
    ) -> bool {
        let mut complete = true;
        for page in pages {
            if self.page_doc(page).is_err() {
                complete = false;
                continue;
            }
            if pass(self, page).is_err() {
                self.docs.clear();
                complete = false;
            }
            self.close_page(page);
        }
        complete
    }

    fn migrate_tables(&mut self, page: &PageId) -> Result<(), Error> {
        let written = self.migrate_database_blocks(page)?;
        if written.new.is_empty() {
            return Ok(());
        }
        self.write_migrated(written.also(vec![Document::Page(page.clone()), Document::Workspace]))
    }

    fn migrate_sections(&mut self, page: &PageId) -> Result<(), Error> {
        let absorbed = section::absorbed_blocks(self.page_doc(page)?);
        let migrated = section::migrate_page(self.page_doc(page)?)?;
        if migrated.is_empty() {
            return Ok(());
        }
        for block in &migrated {
            self.register_section(page, block)?;
        }
        self.write_migrated(
            Written::default().also(vec![Document::Page(page.clone()), Document::Workspace]),
        )?;
        let mut removed = Vec::new();
        for block in &absorbed {
            removed.extend(unindexed(&mut self.store, Found::Text, block.as_str())?);
        }
        self.store.index(&removed, None)
    }

    fn migrate_entries(&mut self, page: &PageId) -> Result<(), Error> {
        if !crate::entry_map::complete(self.page_doc(page)?)? {
            return Ok(());
        }
        self.write_migrated(Written::default().also(vec![Document::Page(page.clone())]))
    }

    fn write_migrated(&mut self, written: Written) -> Result<(), Error> {
        let mut writes = Vec::new();
        for (document, mut doc) in written.new {
            writes.push(Write::Replace {
                document,
                snapshot: doc.save(),
            });
        }
        for document in written.touched {
            let snapshot = self.doc(&document)?.save();
            writes.push(Write::Replace { document, snapshot });
        }
        self.store.migrate(&writes)
    }

    pub(crate) fn refresh_section_values(
        &mut self,
        touched: &mut Vec<Document>,
        changed: Option<&[Changed]>,
    ) -> Result<Vec<Changed>, Error> {
        let known = self.known()?;
        let dirty = self.dirty(&known, touched, changed)?;
        let mut changed_out = Vec::new();
        let mut wrote = Vec::new();
        let mut registry_changed = false;
        for (page, block) in dirty {
            let runs = self.page_runs(&page, &block).unwrap_or_default();
            if runs.is_empty() || self.only_shown(&page)? {
                registry_changed |= self.unregister(&page, &block)?;
                continue;
            }
            #[cfg(test)]
            RECALCULATED.with(|count| count.set(count.get() + 1));
            self.unread_source = false;
            let (texts, reads) = self.evaluate_runs(&page, &runs);
            let mut turned: Vec<_> = runs.iter().zip(&texts).collect();
            turned.retain(|(run, shown)| run.stored != **shown);
            let page_unread =
                |w: &mut Self| matches!(w.area_of(&page), Err(error) if error != Error::NotFound);
            if self.unread_source || !turned.is_empty() && page_unread(self) {
                turned.retain(|(run, _)| run.stored.is_empty());
            }
            let doc = self.doc(&Document::Page(page.clone()))?;
            let object = model::section_object(doc, block.as_str()).ok_or(Error::NotFound)?;
            for (run, shown) in &turned {
                section::set_value(doc, &object, run, shown)?;
            }
            if !turned.is_empty() {
                wrote.push(page.clone());
                changed_out.push(Changed::Block(page.clone(), block.clone()));
            }
            registry_changed |= self.register(&page, &block, &reads)?;
        }
        for page in wrote {
            let document = Document::Page(page);
            if !touched.contains(&document) {
                touched.push(document);
            }
        }
        if registry_changed && !touched.contains(&Document::Workspace) {
            touched.push(Document::Workspace);
        }
        Ok(changed_out)
    }

    pub(crate) fn refresh_shown_values(
        &mut self,
        touched: &mut Vec<Document>,
        changed: &mut Vec<Changed>,
        index: &mut Vec<IndexWrite>,
    ) -> Result<(), Error> {
        let more = self.refresh_section_values(touched, Some(changed))?;
        let blocks = more.iter().filter_map(|changed| match changed {
            Changed::Block(page, block) => Some((page.clone(), block.clone())),
            _ => None,
        });
        index.extend(self.block_entries(blocks)?);
        changed.extend(more);
        Ok(())
    }
}
