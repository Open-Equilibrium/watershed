use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT, ReadDoc, ScalarValueRef, ValueRef};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::calculation::{self, Used, used_key, used_of};
use crate::moving_date::Today;
use crate::order::Order;
use crate::section::{self, ValueRun};
use crate::source_read::FileState;
use crate::store::{KeptKind, Store, Write};
use crate::value_link;
use crate::workspace::{Workspace, Written};
use crate::workspace_index::unindexed;
use crate::{
    BlockId, BlockKind, Changed, Document, Error, Found, IndexWrite, PageId, Paragraph, SourceId,
    TextMark, app_draft, model,
};

pub(crate) const REGISTRY: &str = "section-values";
pub(crate) const EMPTY: &str = "–";
pub(crate) const HIDDEN: &str = "hidden";
pub(crate) const NOT_COMPUTED: &str = "Not computed yet: Liquid cannot read a Source it uses.";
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

fn digest(formula: &str) -> String {
    let digest = Sha256::digest(formula);
    digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Reads {
    formula: String,
    of: BTreeMap<Used, bool>,
}

impl Reads {
    fn sources(&self) -> impl Iterator<Item = &SourceId> {
        self.of.keys().filter_map(|used| match used {
            Used::Source(source) => Some(source),
            _ => None,
        })
    }

    fn has_files(&self) -> bool {
        self.sources().next().is_some()
    }

    fn reads_today(&self) -> bool {
        self.of.contains_key(&Used::Today)
    }
}

fn encode(values: &[Reads]) -> String {
    let mut words = Vec::new();
    for value in values {
        words.push(format!("={}", value.formula));
        words.extend(value.of.iter().map(|(used, there)| match there {
            true => used_key(used),
            false => format!("!{}", used_key(used)),
        }));
    }
    words.join(" ")
}

fn decode(text: &str) -> Option<Vec<Reads>> {
    let mut values: Vec<Reads> = Vec::new();
    for word in text.split(' ') {
        if let Some(formula) = word.strip_prefix('=') {
            values.push(Reads {
                formula: formula.to_owned(),
                of: BTreeMap::new(),
            });
            continue;
        }
        let (there, key) = match word.strip_prefix('!') {
            Some(key) => (false, key),
            None => (true, word),
        };
        values.last_mut()?.of.insert(used_of(key)?, there);
    }
    Some(values)
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Note {
    files: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    owed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    today: Option<Today>,
}

type Notes = BTreeMap<String, Note>;

#[derive(Clone)]
struct Evaluated {
    shown: String,
    unread: bool,
    reads: BTreeSet<Used>,
}

type Alike = HashMap<String, Evaluated>;

#[derive(Default)]
pub(crate) struct Turned {
    own: BTreeSet<Section>,
    objects: HashSet<Used>,
    pages: HashSet<PageId>,
    views: HashSet<PageId>,
    structure: bool,
    restored: bool,
    brought: Results,
}

pub(crate) type Results = BTreeSet<(Section, String, String)>;

impl Turned {
    pub(crate) fn of(changed: &[Changed]) -> Self {
        let mut turned = Self::default();
        for change in changed {
            match change {
                Changed::Block(page, block) => {
                    turned.own.insert((page.clone(), block.clone()));
                    let block = Used::Block(page.clone(), block.clone());
                    turned.objects.insert(block);
                }
                Changed::Table(table) => {
                    turned.objects.insert(Used::Table(table.clone()));
                }
                Changed::Source(source) => {
                    turned.objects.insert(Used::Source(source.clone()));
                }
                Changed::Today => {
                    turned.objects.insert(Used::Today);
                }
                Changed::Views(page) => {
                    turned.views.insert(page.clone());
                }
                Changed::Pages(_) | Changed::Areas => turned.structure = true,
                _ => {}
            }
        }
        turned
    }

    pub(crate) fn turns(&self, section: &Section, reads: Option<&BTreeSet<Used>>) -> bool {
        self.structure
            || self.views.contains(&section.0)
            || self.own.contains(section)
            || reads.is_none_or(|reads| self.reaches_any(reads))
    }

    fn reaches_any<'a>(&self, reads: impl IntoIterator<Item = &'a Used>) -> bool {
        reads.into_iter().any(|used| {
            let of_page = |page: &PageId| self.pages.contains(page);
            self.objects.contains(used) || matches!(used, Used::Block(page, _) if of_page(page))
        })
    }

    fn reaches(&self, value: &Reads) -> bool {
        self.reaches_any(value.of.keys())
    }

    fn brings_back(&self, section: &Section, formula: &str) -> bool {
        let mut brought = self.brought.iter();
        brought.any(|(on, of, _)| on == section && of == formula)
    }
}

#[derive(Default)]
struct Refreshed {
    computed: bool,
    wrote: bool,
    registered: bool,
}

type Section = (PageId, BlockId);

pub(crate) struct Known {
    section: Section,
    values: Option<Vec<Reads>>,
}

impl Known {
    pub(crate) fn reads(&self) -> impl Iterator<Item = &Used> {
        let values = self.values.iter().flatten();
        values.flat_map(|value| value.of.keys())
    }
}

fn blocks_in(changed: &[Changed]) -> Vec<Section> {
    let blocks = changed.iter().filter_map(|changed| match changed {
        Changed::Block(page, block) => Some((page.clone(), block.clone())),
        _ => None,
    });
    blocks.collect()
}

fn runs_of(doc: &AutoCommit, block: &BlockId) -> Result<Vec<ValueRun>, Error> {
    let text = model::section_object(doc, block.as_str()).ok_or(Error::NotFound)?;
    section::value_runs(doc, &text)
}

fn by_formula(runs: &[ValueRun]) -> Vec<(String, Vec<&ValueRun>)> {
    let mut found: Vec<(String, Vec<&ValueRun>)> = Vec::new();
    for run in runs {
        let formula = digest(&run.formula);
        match found.iter_mut().find(|(known, _)| *known == formula) {
            Some((_, same)) => same.push(run),
            None => found.push((formula, vec![run])),
        }
    }
    found
}

fn shown_section(doc: &AutoCommit, block: &BlockId) -> bool {
    Order::read(doc)
        .window(0, usize::MAX)
        .iter()
        .any(|view| view.kind == BlockKind::Section && view.block == *block)
}

pub(crate) fn may_be_read_later(error: &Error) -> bool {
    matches!(error, Error::Storage(_))
}

impl<S: Store> Workspace<S> {
    fn page_runs(&mut self, (page, block): &Section) -> Result<Vec<ValueRun>, Error> {
        let document = Document::Page(page.clone());
        if self.held(&document)?.is_none() {
            return match self.page_lives(page)? {
                true => Err(Error::NotFound),
                false => Ok(Vec::new()),
            };
        }
        let doc = self.doc(&document)?;
        let runs = match runs_of(doc, block) {
            Ok(runs) if !runs.is_empty() && shown_section(doc, block) => runs,
            Ok(_) | Err(Error::NotFound) => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        match self.only_shown(page)? {
            true => Ok(Vec::new()),
            false => Ok(runs),
        }
    }

    pub(crate) fn value_formulas(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<BTreeSet<String>, Error> {
        let runs = runs_of(self.page_doc(page)?, block)?.into_iter();
        Ok(runs.map(|run| run.formula).collect())
    }

    pub(crate) fn legible_section(
        &mut self,
        page: &PageId,
        block: &BlockId,
        hidden: &[String],
    ) -> Result<Vec<Paragraph>, Error> {
        let mut paragraphs = self.section(page, block)?.unwrap_or_default();
        section::show_values(&mut paragraphs, |formula| {
            let hidden = hidden.iter().any(|known| known == formula);
            hidden.then(|| HIDDEN.to_owned())
        });
        Ok(paragraphs)
    }

    pub(crate) fn value_ids(&mut self, page: &PageId) -> Result<Vec<String>, Error> {
        let views = self.views(page, 0, usize::MAX)?.into_iter();
        let sections = views.filter(|view| view.kind == BlockKind::Section);
        let sections: Vec<BlockId> = sections.map(|view| view.block).collect();
        value_link::ids_of(self.page_doc(page)?, &sections)
    }

    fn known(&mut self) -> Result<Vec<Known>, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let Some(map) = model::child(workspace, &ROOT, REGISTRY) else {
            return Ok(Vec::new());
        };
        let mut known = Vec::new();
        for item in workspace.map_range(&map, ..) {
            let Some(section) = parse(&item.key) else {
                continue;
            };
            let values = match item.value {
                ValueRef::Scalar(ScalarValueRef::Str(text)) => decode(&text),
                _ => None,
            };
            known.push(Known { section, values });
        }
        Ok(known)
    }

    fn known_of(&mut self, (page, block): &Section) -> Result<Option<Vec<Reads>>, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let text = model::child(workspace, &ROOT, REGISTRY)
            .and_then(|map| model::string(workspace, &map, &key(page, block)));
        Ok(text.and_then(|text| decode(&text)))
    }

    fn shown_values(&mut self, page: &PageId) -> Result<Vec<Section>, Error> {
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

    fn turned(
        &mut self,
        touched: &[Document],
        changed: Option<&[Changed]>,
    ) -> Result<Turned, Error> {
        let known = self.known()?;
        let on_templates = self.changed_for_readers(&known, changed)?;
        let mut turned = Turned::of(&[changed.unwrap_or_default(), &on_templates].concat());
        let known = known.into_iter().map(|known| known.section);
        let anew: Vec<_> = known
            .filter(|(page, _)| turned.views.contains(page))
            .collect();
        turned.own.extend(anew);
        if changed.is_some() {
            return Ok(turned);
        }
        turned.structure = true;
        turned.restored = true;
        for document in touched {
            match document {
                Document::Page(page) => {
                    turned.own.extend(self.shown_values(page)?);
                    turned.pages.insert(page.clone());
                }
                Document::Table(table) => {
                    turned.objects.insert(Used::Table(table.clone()));
                }
                _ => {}
            }
        }
        Ok(turned)
    }

    fn is_there(&mut self, used: &Used, home: &PageId) -> Option<bool> {
        let there = match used {
            Used::Table(table) => self.table_name(table).map(|name| name.is_some()),
            Used::Block(page, block) => {
                if page != home {
                    match self.page_lives(page) {
                        Ok(true) => {}
                        other => return other.ok(),
                    }
                }
                let doc = self.doc(&Document::Page(page.clone()));
                doc.map(|doc| model::live(doc, model::BLOCKS, block.as_str()).is_some())
            }
            Used::Source(source) => match self.area_of_source(source) {
                Err(Error::NotFound) => Ok(false),
                area => area.map(|_| true),
            },
            Used::Today => Ok(true),
        };
        there.ok()
    }

    fn comes_or_goes(&mut self, value: &Reads, home: &PageId) -> bool {
        let mut reads = value.of.iter();
        reads.any(|(used, there)| self.is_there(used, home).is_some_and(|now| now != *there))
    }

    fn register(&mut self, (page, block): &Section, values: &[Reads]) -> Result<bool, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let map = model::top(workspace, REGISTRY)?;
        let known = key(page, block);
        let encoded = encode(values);
        let stored = workspace
            .get(&map, known.as_str())?
            .and_then(|(value, _)| value.as_str().map(str::to_string));
        if stored.as_deref() == Some(encoded.as_str()) {
            return Ok(false);
        }
        workspace.put(&map, known.as_str(), encoded)?;
        Ok(true)
    }

    fn unregister(&mut self, section: &Section) -> Result<bool, Error> {
        self.note(section, Notes::new())?;
        let workspace = self.doc(&Document::Workspace)?;
        let Some(map) = model::child(workspace, &ROOT, REGISTRY) else {
            return Ok(false);
        };
        let known = key(&section.0, &section.1);
        if workspace.get(&map, known.as_str())?.is_none() {
            return Ok(false);
        }
        workspace.delete(&map, known.as_str())?;
        Ok(true)
    }

    fn notes(&mut self, (page, block): &Section) -> Result<Notes, Error> {
        let at = key(page, block);
        let waiting = self.pending.iter().rev().find_map(|write| match write {
            Write::Keep {
                kind: KeptKind::Value,
                id,
                value,
            } if *id == at => Some(value.clone()),
            _ => None,
        });
        let kept = match waiting {
            Some(kept) => kept,
            None => self.store.kept(KeptKind::Value, &at)?,
        };
        Ok(kept
            .and_then(|kept| serde_json::from_str(&kept).ok())
            .unwrap_or_default())
    }

    fn note(&mut self, section: &Section, notes: Notes) -> Result<(), Error> {
        if self.notes(section)? == notes {
            return Ok(());
        }
        let value = match notes.is_empty() {
            true => None,
            false => Some(serde_json::to_string(&notes).map_err(|_| Error::WrongKind)?),
        };
        self.pending.push(Write::Keep {
            kind: KeptKind::Value,
            id: key(&section.0, &section.1),
            value,
        });
        Ok(())
    }

    pub(crate) fn forget_file(&mut self, source: &SourceId) -> Result<(), Error> {
        for (id, _) in self.store.kept_under(KeptKind::Value, "")? {
            let Some(section) = parse(&id) else {
                continue;
            };
            let mut notes = self.notes(&section)?;
            for note in notes.values_mut() {
                note.files.remove(source.as_str());
            }
            self.note(&section, notes)?;
        }
        Ok(())
    }

    fn evaluated(&mut self, formula: &str, page: Option<&PageId>) -> Evaluated {
        self.unread_source = false;
        let (value, reads) = calculation::evaluate_uses(self, formula, page);
        Evaluated {
            shown: or_dash(&value.to_string()).to_owned(),
            unread: self.unread_source,
            reads,
        }
    }

    fn evaluated_alike(&mut self, formula: &str, page: &PageId, alike: &mut Alike) -> Evaluated {
        if let Some(known) = alike.get(formula) {
            return known.clone();
        }
        let now = self.evaluated(formula, Some(page));
        if !now.unread && now.reads.iter().all(|used| matches!(used, Used::Table(_))) {
            alike.insert(formula.to_owned(), now.clone());
        }
        now
    }

    pub(crate) fn show_values(
        &mut self,
        page: &PageId,
        block: &BlockId,
        section: &mut [Paragraph],
    ) {
        let reads = self.at_one_look(|w| {
            let mut reads = BTreeSet::new();
            let runs = section.iter_mut().flat_map(|paragraph| &mut paragraph.runs);
            for mark in runs.flat_map(|run| &mut run.marks) {
                if let TextMark::Value { formula, shown, .. } = mark {
                    let now = w.evaluated(formula, Some(page));
                    *shown = if now.unread { String::new() } else { now.shown };
                    reads.extend(now.reads);
                }
            }
            reads
        });
        let loaded = self.docs.get_mut(&Document::Page(page.clone()));
        if let Some(held) = loaded.and_then(|loaded| loaded.follows.valued.get_mut(block)) {
            *held = Some(reads);
        }
    }

    pub(crate) fn first_shown(&mut self, formula: &str) -> String {
        let now = self.evaluated(formula, None);
        if now.unread { String::new() } else { now.shown }
    }

    fn reads_of(&mut self, formula: &str, now: &Evaluated, home: &PageId) -> Reads {
        let files = now.reads.iter().any(|used| matches!(used, Used::Source(_)));
        let mut of = BTreeMap::new();
        for used in &now.reads {
            let there = !files || self.is_there(used, home).unwrap_or(true);
            of.insert(used.clone(), there);
        }
        Reads {
            formula: formula.to_owned(),
            of,
        }
    }

    pub(crate) fn register_section(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<bool, Error> {
        let section = (page.clone(), block.clone());
        let runs = self.page_runs(&section)?;
        if runs.is_empty() {
            return self.unregister(&section);
        }
        let mut values = Vec::new();
        for (formula, runs) in by_formula(&runs) {
            let now = self.evaluated(&runs[0].formula, Some(page));
            values.push(self.reads_of(&formula, &now, page));
        }
        self.register(&section, &values)
    }

    pub(crate) fn migrate_values(&mut self) -> Result<bool, Error> {
        let mut pages = Vec::new();
        let mut areas = true;
        for area in self.all_areas()? {
            match self.pages(&area.id) {
                Ok(held) => pages.extend(held.into_iter().map(|page| page.id)),
                Err(error) => areas &= !may_be_read_later(&error),
            }
        }
        let rows = self.pages_beside_the_live(&mut pages)?;
        let tables = self.migrate_each(&pages, Self::migrate_tables);
        let sections = self.migrate_each(&pages, Self::migrate_sections);
        let entries = self.migrate_each(&pages, Self::migrate_entries);
        Ok(areas && rows && tables && sections && entries)
    }

    fn pages_beside_the_live(&mut self, pages: &mut Vec<PageId>) -> Result<bool, Error> {
        for area in self.all_areas()? {
            let Ok(doc) = self.doc(&Document::Area(area.id)) else {
                continue;
            };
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
                Err(error) => complete &= !may_be_read_later(&error),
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
            if let Err(error) = self.page_doc(page) {
                complete &= !may_be_read_later(&error);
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

    pub(crate) fn migrate_drafts(&mut self) -> Result<bool, Error> {
        let mut complete = true;
        for (app, ..) in model::placements(self.doc(&Document::Workspace)?, model::APPS) {
            let document = Document::App(BlockId::stored(&app));
            let moved = self.visiting(document.clone(), |w| {
                match app_draft::move_old_draft(w.doc(&document)?)? {
                    Some(_) => w.write_migrated(Written::default().also(vec![document.clone()])),
                    None => Ok(()),
                }
            });
            if let Err(error) = moved {
                self.docs.remove(&document);
                complete &= !may_be_read_later(&error);
            }
        }
        Ok(complete)
    }

    fn migrate_tables(&mut self, page: &PageId) -> Result<(), Error> {
        if !self.page_lives(page)? {
            return Ok(());
        }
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

    pub(crate) fn results_on(&mut self, documents: &[Document]) -> Result<Results, Error> {
        let mut results = Results::new();
        for Known { section, .. } in self.known()? {
            let document = Document::Page(section.0.clone());
            if !documents.contains(&document) {
                continue;
            }
            let Ok(runs) = runs_of(self.doc(&document)?, &section.1) else {
                continue;
            };
            let runs = runs.into_iter();
            results.extend(runs.map(|run| (section.clone(), digest(&run.formula), run.stored)));
        }
        Ok(results)
    }

    pub(crate) fn refresh_undone_values(
        &mut self,
        touched: &mut Vec<Document>,
        changed: &[Changed],
        before: &Results,
    ) -> Result<(), Error> {
        if changed.is_empty() {
            return Ok(());
        }
        let pages: BTreeSet<_> = before.iter().map(|((page, _), ..)| page.clone()).collect();
        let pages: Vec<_> = pages.into_iter().map(Document::Page).collect();
        let now = self.results_on(&pages)?;
        let mut turned = self.turned(touched, Some(changed))?;
        turned.brought = now.difference(before).cloned().collect();
        self.refresh_turned(&turned, touched)?;
        Ok(())
    }

    pub(crate) fn refresh_section_values(
        &mut self,
        touched: &mut Vec<Document>,
        changed: Option<&[Changed]>,
    ) -> Result<Vec<Changed>, Error> {
        if changed.is_some_and(<[Changed]>::is_empty) {
            return Ok(Vec::new());
        }
        let turned = self.turned(touched, changed)?;
        self.refresh_turned(&turned, touched)
    }

    fn refresh_turned(
        &mut self,
        turned: &Turned,
        touched: &mut Vec<Document>,
    ) -> Result<Vec<Changed>, Error> {
        let mut sections = turned.own.clone();
        for known in self.known()? {
            let reached = known.values.is_none_or(|values| {
                let mut values = values.iter();
                values.any(|value| turned.structure || turned.reaches(value))
            });
            if reached {
                sections.insert(known.section);
            }
        }
        let (changed, _) = self.refresh_sections(sections, Some(turned), touched)?;
        Ok(changed)
    }

    fn refresh_sections(
        &mut self,
        sections: impl IntoIterator<Item = Section>,
        turned: Option<&Turned>,
        touched: &mut Vec<Document>,
    ) -> Result<(Vec<Changed>, bool), Error> {
        self.at_one_look(|w| {
            let mut changed = Vec::new();
            let mut computed = false;
            let mut alike = Alike::new();
            for section in sections {
                if turned.is_none() && w.waits_for_draft(&section.0) {
                    w.files_waiting.insert(section);
                    continue;
                }
                let refreshed = w.refresh_section(&section, turned, &mut alike)?;
                let mut touch = |document: Document| {
                    if !touched.contains(&document) {
                        touched.push(document);
                    }
                };
                computed |= refreshed.computed;
                if refreshed.registered {
                    touch(Document::Workspace);
                }
                if refreshed.wrote {
                    touch(Document::Page(section.0.clone()));
                    changed.push(Changed::Block(section.0, section.1));
                }
            }
            Ok((changed, computed))
        })
    }

    fn refresh_section(
        &mut self,
        section: &Section,
        turned: Option<&Turned>,
        alike: &mut Alike,
    ) -> Result<Refreshed, Error> {
        let page = &section.0;
        let Ok(runs) = self.page_runs(section) else {
            return Ok(Refreshed::default());
        };
        if runs.is_empty() {
            let registered = self.unregister(section)?;
            return Ok(Refreshed {
                registered,
                ..Refreshed::default()
            });
        }
        let away = matches!(self.area_of(page), Err(error) if error != Error::NotFound);
        let known = self.notes(section)?;
        let registered = self.known_of(section)?.unwrap_or_default();
        let mut notes = Notes::new();
        let mut values = Vec::new();
        let mut evaluated = false;
        let mut computed = Vec::new();
        for (formula, runs) in by_formula(&runs) {
            let mut value = registered
                .iter()
                .find(|value| value.formula == formula)
                .cloned();
            let mut note = known.get(&formula).cloned();
            let due = self.is_due(section, &runs, value.as_ref(), note.as_ref(), turned);
            let unknown = value.is_none();
            if due || unknown {
                #[cfg(test)]
                RECALCULATED.with(|count| count.set(count.get() + 1));
                evaluated = true;
                let now = self.evaluated_alike(&runs[0].formula, page, alike);
                let mut reads = self.reads_of(&formula, &now, page);
                if now.unread {
                    for (used, there) in value.into_iter().flat_map(|value| value.of) {
                        let there = self.is_there(&used, page).unwrap_or(there);
                        reads.of.entry(used).or_insert(there);
                    }
                }
                let due = due || turned.is_some() && unknown && !reads.has_files();
                if due && (now.unread || away) {
                    if runs.iter().any(|run| !run.stored.is_empty()) {
                        note.get_or_insert_default().owed = true;
                    }
                } else if due {
                    note = Some(Note {
                        today: reads.reads_today().then(|| self.today()),
                        ..Note::default()
                    });
                    let stale = runs.into_iter().filter(|run| run.stored != now.shown);
                    computed.extend(stale.map(|run| (run, now.shown.clone())));
                }
                value = Some(reads);
            }
            let Some(value) = value else {
                continue;
            };
            if value.has_files() || value.reads_today() {
                let mut note = note.unwrap_or_default();
                for source in value.sources() {
                    if !note.files.contains_key(source.as_str())
                        && let FileState::Read(print) = self.file_state(source)
                    {
                        note.files.insert(source.to_string(), print);
                    }
                }
                notes.insert(formula, note);
            }
            values.push(value);
        }
        let doc = self.doc(&Document::Page(page.clone()))?;
        let object = model::section_object(doc, section.1.as_str()).ok_or(Error::NotFound)?;
        for (run, shown) in &computed {
            section::set_value(doc, &object, run, shown)?;
        }
        let wrote = !computed.is_empty();
        self.note(section, notes)?;
        Ok(Refreshed {
            computed: evaluated,
            wrote,
            registered: self.register(section, &values)?,
        })
    }

    fn is_due(
        &mut self,
        section: &Section,
        runs: &[&ValueRun],
        value: Option<&Reads>,
        note: Option<&Note>,
        turned: Option<&Turned>,
    ) -> bool {
        if let Some(turned) = turned {
            let own = turned.own.contains(section);
            let input = match value {
                None => own,
                Some(value) if own && turned.restored || turned.reaches(value) => true,
                Some(value) if own && turned.brings_back(section, &value.formula) => true,
                Some(_) if !turned.structure => false,
                Some(value) => !value.has_files() || self.comes_or_goes(value, &section.0),
            };
            if input {
                return true;
            }
        }
        let empty = runs.iter().any(|run| run.stored.is_empty());
        let Some(value) = value else {
            return empty;
        };
        let noted = note.and_then(|note| note.today);
        let mut differs = value.reads_today() && noted != Some(self.today());
        for source in value.sources() {
            let state = self.file_state(source);
            let noted = note.and_then(|note| note.files.get(source.as_str()));
            match state {
                FileState::Unread => return false,
                FileState::Read(print) => differs |= noted.is_some_and(|noted| *noted != print),
                FileState::Gone => {}
            }
        }
        let apart = runs.iter().any(|run| run.stored != runs[0].stored);
        let due = empty || apart || differs || note.is_some_and(|note| note.owed);
        if due && turned.is_some() && value.has_files() {
            self.files_due.insert(section.clone());
            return false;
        }
        due
    }

    pub(crate) fn settle_files(&mut self, changed: &mut Vec<Changed>) {
        let mut due = std::mem::take(&mut self.files_due);
        due.extend(std::mem::take(&mut self.files_waiting));
        if due.is_empty() {
            return;
        }
        let settled = self.follow_files(|w| {
            let mut touched = Vec::new();
            let (changed, _) = w.refresh_sections(due, None, &mut touched)?;
            Ok((touched, changed))
        });
        changed.extend(settled.unwrap_or_default());
    }

    pub fn source_changed(&mut self, source: &SourceId) -> Result<Vec<Changed>, Error> {
        self.look_again(source);
        self.refresh_all_that_read(&Used::Source(source.clone()))
    }

    pub fn day_began(&mut self) -> Result<Vec<Changed>, Error> {
        self.refresh_all_that_read(&Used::Today)
    }

    fn refresh_all_that_read(&mut self, used: &Used) -> Result<Vec<Changed>, Error> {
        self.follow_files(|w| {
            let known = w.known()?.into_iter();
            let over = known.filter(|known| known.reads().any(|read| read == used));
            let sections: Vec<_> = over.map(|known| known.section).collect();
            let mut touched = Vec::new();
            let (changed, _) = w.refresh_sections(sections, None, &mut touched)?;
            Ok((touched, changed))
        })
    }

    pub fn values_shown(&mut self, page: &PageId, block: &BlockId) -> Result<Vec<Changed>, Error> {
        let section = (page.clone(), block.clone());
        self.follow_files(|w| {
            let mut touched = Vec::new();
            let shown = [section.clone()];
            let (mut changed, computed) = w.refresh_sections(shown, None, &mut touched)?;
            if computed {
                let read: BTreeSet<_> = w.sources_of_values(page, block)?.into_iter().collect();
                let beside = |known: &Known| {
                    let mut values = known.values.iter().flatten();
                    known.section.0 == *page
                        && known.section != section
                        && values.any(|value| value.sources().any(|source| read.contains(source)))
                };
                let known = w.known()?.into_iter();
                let sections = known.filter(beside).map(|known| known.section);
                let sections: Vec<_> = sections.collect();
                changed.extend(w.refresh_sections(sections, None, &mut touched)?.0);
            }
            Ok((touched, changed))
        })
    }

    pub fn sources_of_values(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Vec<SourceId>, Error> {
        let section = (page.clone(), block.clone());
        let values = match self.only_shown(page)? {
            true => None,
            false => self.known_of(&section)?,
        };
        let known = Known { section, values };
        let shown = self.read_on_shown(page, block)?;
        let sources = known.reads().chain(&shown).filter_map(|used| match used {
            Used::Source(source) => Some(source.clone()),
            _ => None,
        });
        let sources: BTreeSet<_> = sources.collect();
        Ok(sources.into_iter().collect())
    }

    fn follow_files(
        &mut self,
        refresh: impl FnOnce(&mut Self) -> Result<(Vec<Document>, Vec<Changed>), Error>,
    ) -> Result<Vec<Changed>, Error> {
        self.scanning(|w| {
            let refreshed = w.at_one_look(refresh).and_then(|(touched, changed)| {
                let index = w.block_entries(blocks_in(&changed))?;
                Ok((touched, changed, index))
            });
            let (touched, changed, index) = refreshed.inspect_err(|_| w.rollback())?;
            w.write_unrecorded(&touched, &index)?;
            Ok(changed)
        })
    }

    fn read_on_shown(&mut self, page: &PageId, block: &BlockId) -> Result<BTreeSet<Used>, Error> {
        if !self.shows_values(page, block) {
            return Ok(BTreeSet::new());
        }
        self.section(page, block)?;
        let loaded = self.docs.get(&Document::Page(page.clone()));
        let reads = loaded.and_then(|loaded| loaded.follows.valued.get(block)?.clone());
        Ok(reads.unwrap_or_default())
    }

    fn lacks_a_result(&mut self, (page, block): &Section) -> bool {
        let section = self.section(page, block).ok().flatten();
        let paragraphs = section.unwrap_or_default().into_iter();
        let mut marks = paragraphs
            .flat_map(|text| text.runs)
            .flat_map(|run| run.marks);
        marks.any(|mark| matches!(mark, TextMark::Value { shown, .. } if shown.is_empty()))
    }

    pub(crate) fn has_uncomputed(&mut self, page: &PageId) -> Result<bool, Error> {
        let sections = self.shown_values(page)?;
        Ok(sections.iter().any(|section| self.lacks_a_result(section)))
    }

    pub(crate) fn refresh_shown_values(
        &mut self,
        touched: &mut Vec<Document>,
        changed: &mut Vec<Changed>,
        index: &mut Vec<IndexWrite>,
    ) -> Result<(), Error> {
        let more = self.refresh_section_values(touched, Some(changed))?;
        index.extend(self.block_entries(blocks_in(&more))?);
        changed.extend(more);
        Ok(())
    }
}
