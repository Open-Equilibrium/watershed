use std::collections::{BTreeMap, BTreeSet, HashSet};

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
    BlockId, BlockKind, Changed, Document, Error, Failure, Found, IndexWrite, PageId, SourceId,
    Value,
};

pub(crate) const REGISTRY: &str = "section-values";
const EMPTY: &str = "–";
const NO_READS: &str = "-";
pub(crate) const NOT_COMPUTED: &str =
    "Not computed yet: Liquid cannot read the file of a Source it uses.";
pub(crate) const MAX_VALUES: usize = 200;

#[cfg(test)]
thread_local! {
    pub(crate) static RECALCULATED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn or_dash(text: &str) -> &str {
    if text.is_empty() { EMPTY } else { text }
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

struct Evaluated {
    shown: String,
    failed: bool,
    unread: bool,
    sources: Vec<SourceId>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Cause {
    File,
    Around,
    Input,
}

#[derive(Default)]
struct Refreshed {
    wrote: bool,
    registered: bool,
}

type Section = (PageId, BlockId);

pub(crate) fn file_key(source: &SourceId) -> String {
    format!("source-read:{source}")
}

fn is_failure(shown: &str) -> bool {
    use Failure::{Div0, Name, Num, Ref, Value};
    let failures = [Div0, Value, Ref, Name, Num];
    failures.iter().any(|failure| failure.to_string() == shown)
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
        of_own: Cause,
    ) -> Result<BTreeMap<Section, Cause>, Error> {
        let mut own = BTreeSet::new();
        let mut objects = HashSet::new();
        let mut structure = changed.is_none();
        if changed.is_none() {
            for document in touched {
                match document {
                    Document::Page(page) => own.extend(self.shown_values(page)?),
                    Document::Table(table) => {
                        objects.insert(Used::Table(table.clone()));
                    }
                    _ => {}
                }
            }
        }
        for change in changed.into_iter().flatten() {
            match change {
                Changed::Block(page, block) => {
                    own.insert((page.clone(), block.clone()));
                    objects.insert(Used::Block(page.clone(), block.clone()));
                }
                Changed::Table(table) => {
                    objects.insert(Used::Table(table.clone()));
                }
                Changed::Source(source) => {
                    objects.insert(Used::Source(source.clone()));
                }
                Changed::Views(page) => own.extend(
                    known
                        .iter()
                        .filter(|known| known.page == *page)
                        .map(|known| (known.page.clone(), known.block.clone())),
                ),
                Changed::Pages(_) | Changed::Areas => structure = true,
                _ => {}
            }
        }
        let mut dirty: BTreeMap<_, _> = own.into_iter().map(|own| (own, of_own)).collect();
        for known in known {
            let read = |used: &Used| {
                let of_page = |page: &PageId| touched.contains(&Document::Page(page.clone()));
                objects.contains(used)
                    || changed.is_none() && matches!(used, Used::Block(page, _) if of_page(page))
            };
            let cause = match &known.reads {
                None => Cause::Input,
                Some(reads) if reads.iter().any(read) => Cause::Input,
                _ if structure => Cause::Around,
                _ => continue,
            };
            let section = (known.page.clone(), known.block.clone());
            let held = dirty.entry(section).or_insert(cause);
            *held = cause.max(*held);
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

    fn evaluated(&mut self, formula: &str, page: Option<&PageId>) -> (Evaluated, BTreeSet<Used>) {
        self.unread_source = false;
        let (value, reads) = calculation::evaluate_uses(self, formula, page);
        let sources = reads.iter().filter_map(|used| match used {
            Used::Source(source) => Some(source.clone()),
            _ => None,
        });
        let evaluated = Evaluated {
            shown: or_dash(&value.to_string()).to_owned(),
            failed: matches!(value, Value::Error(_)),
            unread: self.unread_source,
            sources: sources.collect(),
        };
        (evaluated, reads)
    }

    pub(crate) fn first_shown(&mut self, formula: &str) -> String {
        let (now, _) = self.evaluated(formula, None);
        if now.unread { String::new() } else { now.shown }
    }

    fn evaluate_runs(
        &mut self,
        page: &PageId,
        runs: &[ValueRun],
    ) -> (Vec<Evaluated>, BTreeSet<Used>) {
        let mut reads = BTreeSet::new();
        let mut texts = Vec::with_capacity(runs.len());
        for run in runs {
            let (evaluated, run_reads) = self.evaluated(&run.formula, Some(page));
            reads.extend(run_reads);
            texts.push(evaluated);
        }
        (texts, reads)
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
        of_own: Cause,
    ) -> Result<Vec<Changed>, Error> {
        if changed.is_some_and(<[Changed]>::is_empty) {
            return Ok(Vec::new());
        }
        let known = self.known()?;
        let dirty = self.dirty(&known, touched, changed, of_own)?;
        self.refresh_sections(dirty, touched)
    }

    fn refresh_sections(
        &mut self,
        dirty: BTreeMap<Section, Cause>,
        touched: &mut Vec<Document>,
    ) -> Result<Vec<Changed>, Error> {
        self.read_files = Some(BTreeMap::new());
        let mut changed = Vec::new();
        let mut registered = false;
        for (section, cause) in dirty {
            let refreshed = self.refresh_section(&section, cause);
            let refreshed = refreshed.inspect_err(|_| self.read_files = None)?;
            registered |= refreshed.registered;
            if refreshed.wrote {
                let document = Document::Page(section.0.clone());
                if !touched.contains(&document) {
                    touched.push(document);
                }
                changed.push(Changed::Block(section.0, section.1));
            }
        }
        self.read_files = None;
        if registered && !touched.contains(&Document::Workspace) {
            touched.push(Document::Workspace);
        }
        Ok(changed)
    }

    fn refresh_section(
        &mut self,
        (page, block): &Section,
        cause: Cause,
    ) -> Result<Refreshed, Error> {
        let runs = self.page_runs(page, block).unwrap_or_default();
        if runs.is_empty() {
            let registered = self.unregister(page, block)?;
            return Ok(Refreshed {
                registered,
                ..Refreshed::default()
            });
        }
        #[cfg(test)]
        RECALCULATED.with(|count| count.set(count.get() + 1));
        let (texts, reads) = self.evaluate_runs(page, &runs);
        let fresh = self.changed_here(&texts)?;
        let mut turned: Vec<_> = runs.iter().zip(&texts).collect();
        turned.retain(|(run, now)| {
            let of_files = now.sources.iter().any(|source| fresh.contains_key(source));
            let changed_here = now
                .sources
                .iter()
                .any(|source| fresh.get(source) == Some(&true));
            let computes = match cause {
                Cause::Input => true,
                Cause::Around => !of_files || now.failed || is_failure(&run.stored),
                Cause::File => false,
            };
            !now.unread
                && run.stored != now.shown
                && (run.stored.is_empty() || changed_here || computes)
        });
        if !turned.is_empty()
            && matches!(self.area_of(page), Err(error) if error != Error::NotFound)
        {
            turned.clear();
        }
        let doc = self.doc(&Document::Page(page.clone()))?;
        let object = model::section_object(doc, block.as_str()).ok_or(Error::NotFound)?;
        for (run, now) in &turned {
            section::set_value(doc, &object, run, &now.shown)?;
        }
        Ok(Refreshed {
            wrote: !turned.is_empty(),
            registered: self.register(page, block, &reads)?,
        })
    }

    fn changed_here(&mut self, texts: &[Evaluated]) -> Result<BTreeMap<SourceId, bool>, Error> {
        let mut found = BTreeMap::new();
        for source in texts.iter().flat_map(|now| &now.sources) {
            let read = self.read_files.as_ref().and_then(|read| read.get(source));
            let Some(read) = read.filter(|_| !found.contains_key(source)).cloned() else {
                continue;
            };
            let known = self.remembered(&file_key(source))?;
            if known.is_none() {
                self.remember(&file_key(source), Some(&read))?;
            }
            found.insert(source.clone(), known.is_some_and(|known| known != read));
        }
        Ok(found)
    }

    pub fn source_changed(&mut self, source: &SourceId) -> Result<Vec<Changed>, Error> {
        self.scanning(|w| w.follow_file(source, None))
    }

    pub fn values_shown(&mut self, page: &PageId, block: &BlockId) -> Result<Vec<Changed>, Error> {
        let mut changed = Vec::new();
        for source in self.sources_of_values(page, block)? {
            changed.extend(self.scanning(|w| w.follow_file(&source, Some((page, block))))?);
        }
        Ok(changed)
    }

    pub fn sources_of_values(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Vec<SourceId>, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let reads = model::child(workspace, &ROOT, REGISTRY)
            .and_then(|map| model::string(workspace, &map, &key(page, block)))
            .and_then(|text| decode(&text));
        let reads = reads.into_iter().flatten();
        Ok(reads
            .filter_map(|used| match used {
                Used::Source(source) => Some(source),
                _ => None,
            })
            .collect())
    }

    fn follow_file(
        &mut self,
        source: &SourceId,
        shown: Option<(&PageId, &BlockId)>,
    ) -> Result<Vec<Changed>, Error> {
        let Ok((_, table)) = self.source_table(source) else {
            return Ok(Vec::new());
        };
        let now = table.fingerprint();
        let before = self.remembered(&file_key(source))?;
        let turned = before.as_ref().is_some_and(|before| *before != now);
        let used = Used::Source(source.clone());
        let mut over = BTreeMap::new();
        for known in self.known()? {
            let reads = known.reads.is_some_and(|reads| reads.contains(&used));
            let asked = turned || shown.is_none_or(|shown| shown == (&known.page, &known.block));
            if reads && asked && (turned || self.lacks_a_result(&known.page, &known.block)) {
                over.insert((known.page, known.block), Cause::File);
            }
        }
        let mut touched = Vec::new();
        let changed = self.refresh_sections(over, &mut touched);
        let changed = changed.inspect_err(|_| self.rollback())?;
        let blocks = changed.iter().filter_map(|changed| match changed {
            Changed::Block(page, block) => Some((page.clone(), block.clone())),
            _ => None,
        });
        let index = self.block_entries(blocks);
        let index = index.inspect_err(|_| self.rollback())?;
        let mut kept = Vec::new();
        if before.as_ref() != Some(&now) {
            kept.push(Write::Remember {
                key: file_key(source),
                value: Some(now),
            });
        }
        if touched.is_empty() && kept.is_empty() {
            return Ok(changed);
        }
        self.write_unrecorded(&touched, kept)?;
        self.store.index(&index, None)?;
        Ok(changed)
    }

    fn lacks_a_result(&mut self, page: &PageId, block: &BlockId) -> bool {
        let runs = self.page_runs(page, block).unwrap_or_default();
        runs.iter().any(|run| run.stored.is_empty())
    }

    pub(crate) fn has_uncomputed(&mut self, page: &PageId) -> Result<bool, Error> {
        let sections = self.shown_values(page)?;
        Ok(sections
            .iter()
            .any(|(page, block)| self.lacks_a_result(page, block)))
    }

    pub(crate) fn refresh_shown_values(
        &mut self,
        touched: &mut Vec<Document>,
        changed: &mut Vec<Changed>,
        index: &mut Vec<IndexWrite>,
        of_own: Cause,
    ) -> Result<(), Error> {
        let more = self.refresh_section_values(touched, Some(changed), of_own)?;
        let blocks = more.iter().filter_map(|changed| match changed {
            Changed::Block(page, block) => Some((page.clone(), block.clone())),
            _ => None,
        });
        index.extend(self.block_entries(blocks)?);
        changed.extend(more);
        Ok(())
    }
}
