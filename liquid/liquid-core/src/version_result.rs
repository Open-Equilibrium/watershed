use std::cell::OnceCell;
use std::collections::{BTreeSet, HashSet};

use crate::calculation::{Used, evaluate_uses};
use crate::model;
use crate::section_value::or_dash;
use crate::store::Store;
use crate::version_preview::read_as;
use crate::zone::Moment;
use crate::{Action, ActionId, BlockId, Document, Error, PageId, Workspace};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EarlierResult {
    Shown(String),
    Deleted,
    NotKept(String),
    Outside(String),
}

impl<S: Store> Workspace<S> {
    pub fn earlier_result(
        &mut self,
        page: &PageId,
        to: &ActionId,
        formula: &str,
    ) -> Result<EarlierResult, Error> {
        let action = self.target(to)?;
        let mut then = self.preview(page, to)?;
        let at = Moment {
            at: action.at / 1000,
            zone: self.zone(),
        };
        then.read_at = Some(OnceCell::from(at));
        let mut known = BTreeSet::new();
        loop {
            then.lacking = Some(HashSet::new());
            let (value, reads) = evaluate_uses(&mut then, formula, Some(page));
            let mut wanted = BTreeSet::new();
            for used in reads {
                match used {
                    Used::Today => {}
                    Used::Source(source) => {
                        return match self.source_name(&source) {
                            Err(Error::NotFound) => Ok(EarlierResult::Deleted),
                            name => name.map(EarlierResult::Outside),
                        };
                    }
                    Used::Table(table) => drop(wanted.insert(table.to_string())),
                    Used::Block(page, _) => drop(wanted.insert(page.to_string())),
                }
            }
            for document in then.lacking.take().into_iter().flatten() {
                match document {
                    Document::Table(table) => drop(wanted.insert(table.to_string())),
                    Document::Page(page) => drop(wanted.insert(page.to_string())),
                    _ => {}
                }
            }
            let new: Vec<String> = wanted.difference(&known).cloned().collect();
            if new.is_empty() {
                return Ok(EarlierResult::Shown(or_dash(&value.to_string()).to_owned()));
            }
            for id in &new {
                if let Some(reason) = self.lacks(id, &action, &mut then)? {
                    return Ok(reason);
                }
            }
            known.extend(new);
        }
    }

    fn kept_in(&mut self, id: &str) -> Result<Option<(Document, String)>, Error> {
        if let Some(table) = BlockId::parse(id)
            && self.sees_table(&table)?
        {
            let name = self.table_name(&table)?.unwrap_or_default();
            return Ok(Some((Document::Table(table), name)));
        }
        let Some(page) = PageId::parse(id) else {
            return Ok(None);
        };
        let document = Document::Page(page.clone());
        if !self.page_lives(&page)? || self.held(&document)?.is_none() {
            return Ok(None);
        }
        let name = self.page_titles()?.get(&page).cloned().unwrap_or_default();
        Ok(Some((document, name)))
    }

    fn lacks<T: Store>(
        &mut self,
        id: &str,
        action: &Action,
        then: &mut Workspace<T>,
    ) -> Result<Option<EarlierResult>, Error> {
        let Some((document, name)) = self.kept_in(id)? else {
            return Ok(Some(EarlierResult::Deleted));
        };
        let heads = self
            .heads_at(std::slice::from_ref(&document), action)?
            .pop();
        let doc = self.doc(&document)?;
        let Some((_, heads)) = heads.filter(|(_, heads)| model::has_all(doc, heads)) else {
            return Ok(Some(EarlierResult::NotKept(name)));
        };
        if !then.docs.contains_key(&document) {
            let copy = read_as(&document, doc, Some(&heads))?;
            then.hold_copy(document, copy)?;
        }
        Ok(None)
    }
}
