use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT, ReadDoc};

use crate::model;
use crate::order::Order;
use crate::section::{self, ValueRun};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{BlockId, BlockKind, Changed, Document, Error, PageId, calculation};

const REGISTRY: &str = "section-values";
const EMPTY: &str = "–";
pub(crate) const MAX_VALUES: usize = 200;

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
        if !shown_section(doc, block) {
            return Err(Error::NotFound);
        }
        runs_of(doc, block)
    }

    pub(crate) fn refresh_section_values(
        &mut self,
        touched: &mut Vec<Document>,
    ) -> Result<Vec<Changed>, Error> {
        let pages: Vec<PageId> = touched
            .iter()
            .filter_map(|document| match document {
                Document::Page(page) => Some(page.clone()),
                _ => None,
            })
            .collect();
        let tables = touched
            .iter()
            .any(|document| matches!(document, Document::Table(_)));
        if pages.is_empty() && !tables {
            return Ok(Vec::new());
        }
        let mut found = Vec::new();
        for page in &pages {
            let doc = match self.doc(&Document::Page(page.clone())) {
                Ok(doc) => doc,
                Err(Error::NotFound) => continue,
                Err(error) => return Err(error),
            };
            for view in Order::read(doc).window(0, usize::MAX) {
                if view.kind == BlockKind::Section && !runs_of(doc, &view.block)?.is_empty() {
                    found.push((page.clone(), view.block.clone()));
                }
            }
        }
        let mut registry_changed = false;
        let workspace = self.doc(&Document::Workspace)?;
        if !found.is_empty() && model::child(workspace, &ROOT, REGISTRY).is_none() {
            model::create_maps(workspace, &[REGISTRY])?;
        }
        if let Some(map) = model::child(workspace, &ROOT, REGISTRY) {
            for (page, block) in &found {
                let known = key(page, block);
                if workspace.get(&map, known.as_str())?.is_none() {
                    workspace.put(&map, known.as_str(), "")?;
                    registry_changed = true;
                }
            }
        }
        let candidates: Vec<(PageId, BlockId)> = match model::child(workspace, &ROOT, REGISTRY) {
            Some(map) => workspace
                .map_range(&map, ..)
                .filter_map(|item| parse(&item.key))
                .collect(),
            None => Vec::new(),
        };
        let mut changed = Vec::new();
        let mut wrote = Vec::new();
        for (page, block) in candidates {
            let runs = self.page_runs(&page, &block).unwrap_or_default();
            if runs.is_empty() {
                let workspace = self.doc(&Document::Workspace)?;
                if let Some(map) = model::child(workspace, &ROOT, REGISTRY) {
                    let known = key(&page, &block);
                    if workspace.get(&map, known.as_str())?.is_some() {
                        workspace.delete(&map, known.as_str())?;
                        registry_changed = true;
                    }
                }
                continue;
            }
            let shown: Vec<String> = runs
                .iter()
                .map(|run| shown(calculation::evaluate(self, &run.formula).to_string()))
                .collect();
            let doc = self.doc(&Document::Page(page.clone()))?;
            let text = model::section_object(doc, block.as_str()).ok_or(Error::NotFound)?;
            let mut edited = false;
            for (run, shown) in runs.iter().zip(&shown).rev() {
                if run.stored != *shown {
                    section::set_value(doc, &text, run, shown)?;
                    edited = true;
                }
            }
            if edited {
                wrote.push(page.clone());
                changed.push(Changed::Block(page, block));
            }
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
        Ok(changed)
    }
}
