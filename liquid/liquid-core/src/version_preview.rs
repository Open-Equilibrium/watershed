use std::collections::HashMap;

use automerge::{AutoCommit, ChangeHash};

use crate::model::{self, BLOCKS};
use crate::order::Order;
use crate::revision_restore::{hide, lost_views, shown_tables};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    ActionId, BlockId, BlockKind, Document, Error, MemoryStore, PageId, TextMark, database,
    root_map, section, source,
};

const HELD_AS_COPY: &[u8] = b"copy";

pub struct VersionDocuments {
    copies: Vec<(Document, AutoCommit)>,
    saved: Vec<(Document, Vec<u8>)>,
    week_begins: i64,
}

impl VersionDocuments {
    pub fn open<S: Store>(
        self,
        store: impl FnOnce(MemoryStore) -> S,
    ) -> Result<Workspace<S>, Error> {
        let mut held = self.saved;
        let copies = self.copies.iter();
        held.extend(copies.map(|(document, _)| (document.clone(), HELD_AS_COPY.to_vec())));
        let store = store(MemoryStore::holding(held));
        let mut then = Workspace::open_copies(store, self.copies)?;
        then.week_begins = self.week_begins;
        Ok(then)
    }

    pub(crate) fn holds(&self, document: &Document) -> bool {
        self.copies.iter().any(|(known, _)| known == document)
            || self.saved.iter().any(|(known, _)| known == document)
    }

    fn hold(&mut self, document: Document, mut then: AutoCommit) {
        if matches!(document, Document::Page(_) | Document::Table(_)) {
            then.commit();
            self.copies.push((document, then));
        } else {
            self.saved.push((document, then.save()));
        }
    }
}

pub(crate) fn read_as(
    document: &Document,
    doc: &mut AutoCommit,
    heads: Option<&Vec<ChangeHash>>,
) -> Result<AutoCommit, Error> {
    let heads = heads.filter(|heads| model::has_all(doc, heads));
    match (document, heads) {
        (Document::Page(_) | Document::Table(_), Some(heads)) => {
            model::show_at(doc, heads, root_map::names(document))
        }
        (Document::Page(_) | Document::Table(_), None) => Ok(doc.clone()),
        (_, Some(heads)) => model::as_of(doc, heads),
        (_, None) => Ok(doc.fork()),
    }
}

impl<S: Store> Workspace<S> {
    pub fn preview(
        &mut self,
        page: &PageId,
        to: &ActionId,
    ) -> Result<Workspace<MemoryStore>, Error> {
        self.version_documents(page, to)?.open(|store| store)
    }

    pub fn version_documents(
        &mut self,
        page: &PageId,
        to: &ActionId,
    ) -> Result<VersionDocuments, Error> {
        let mut documents = vec![Document::Workspace];
        let mut purged = Vec::new();
        for area in self.all_areas()? {
            let area = Document::Area(area.id);
            let (gone, held) = source::split_purged(self.doc(&area)?);
            purged.extend(gone);
            documents.extend(held.into_iter().map(Document::Source));
            documents.push(area);
        }
        let action = self.target(to)?;
        let mut shown = self.page_then(page, &action)?;
        documents.extend(self.page_documents_at(page, shown.as_ref())?);
        if let Some((table, row)) = self.row_of(page)? {
            for (table, _) in self.places_of(&table, &row)? {
                let table = Document::Table(table);
                if self.held(&table)?.is_some() && !documents.contains(&table) {
                    documents.push(table);
                }
            }
        }
        let mut targets: HashMap<Document, Vec<ChangeHash>> =
            self.heads_at(&documents, &action)?.into_iter().collect();
        let gone = self.gone_at(shown.as_ref())?;
        let hidden = self.hidden_blocks()?;
        for table in shown.iter().flat_map(shown_tables) {
            let table = Document::Table(table);
            if !documents.contains(&table) {
                documents.push(table);
            }
        }
        let mut held = VersionDocuments {
            copies: Vec::new(),
            saved: Vec::new(),
            week_begins: self.week_begins,
        };
        loop {
            let mut linked = Vec::new();
            for document in documents {
                let doc = match self.doc(&document) {
                    Err(Error::NotFound) => continue,
                    doc => doc?,
                };
                let mut then = match (&document, targets.get(&document)) {
                    (Document::Page(_), Some(_)) => shown.take().ok_or(Error::Purged)?,
                    (_, heads) => read_as(&document, doc, heads)?,
                };
                match &document {
                    Document::Page(_) => {
                        let at = then.get_heads();
                        let hidden = lost_views(&then, &at, &gone);
                        hide(&mut then, hidden)?;
                        self.calculate_today(page, &mut then)?;
                    }
                    Document::Area(_) => {
                        for source in &purged {
                            model::mark_purged(&mut then, source::SOURCES, source.as_str())?;
                        }
                    }
                    Document::Workspace => {
                        for (map, id) in &hidden {
                            if let Some(entry) = model::live(&then, map, id) {
                                model::mark_deleted(&mut then, &entry)?;
                            }
                        }
                    }
                    Document::Table(table) => {
                        let targets = database::link_targets(&then, table);
                        linked.extend(targets.into_iter().flatten());
                    }
                    _ => {}
                }
                held.hold(document, then);
            }
            documents = Vec::new();
            for table in linked.into_iter().map(Document::Table) {
                if !documents.contains(&table) && !held.holds(&table) {
                    documents.push(table);
                }
            }
            if documents.is_empty() {
                return Ok(held);
            }
            targets = self.heads_at(&documents, &action)?.into_iter().collect();
        }
    }

    fn calculate_today(&mut self, page: &PageId, then: &mut AutoCommit) -> Result<(), Error> {
        for view in Order::read(then).window(0, usize::MAX) {
            if view.kind != BlockKind::Section {
                continue;
            }
            let Some(text) = section_text(then, &view.block) else {
                continue;
            };
            let runs = section::values_in(then, &text)?;
            let marks = runs.iter().map(|run| TextMark::Value {
                formula: run.formula.clone(),
                shown: String::new(),
                id: None,
            });
            let mut marks: Vec<TextMark> = marks.collect();
            self.at_one_look(|w| w.show_today(page, marks.iter_mut()));
            for (run, mark) in runs.iter().zip(marks) {
                if let TextMark::Value { shown, .. } = mark {
                    section::set_value(then, &text, run, &shown)?;
                }
            }
        }
        Ok(())
    }
}

fn section_text(doc: &AutoCommit, block: &BlockId) -> Option<automerge::ObjId> {
    model::live(doc, BLOCKS, block.as_str())?;
    model::section_object(doc, block.as_str())
}
