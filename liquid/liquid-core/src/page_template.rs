use automerge::AutoCommit;
use automerge::transaction::Transactable;

use crate::database;
use crate::model;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::workspace_table::table_changed;
use crate::{BlockId, Changed, Document, Error, Mutation, PageId};

const SETTING: &str = "page-template";
const OWN_TABLES: &str = "Every row would get its own copy of the Tables and Apps of this template. Keep one Table and show it on the template, filtered by \u{201c}this row\u{201d}.";

pub(crate) fn set(doc: &mut AutoCommit, table: &BlockId, template: &PageId) -> Result<(), Error> {
    let entry = database::entry(doc, table)?;
    doc.put(&entry, SETTING, template.as_str())?;
    Ok(())
}

pub(crate) fn setting(doc: &AutoCommit, table: &BlockId) -> Option<PageId> {
    let entry = database::entry(doc, table).ok()?;
    let id = model::string(doc, &entry, SETTING)?;
    (!id.is_empty()).then(|| PageId::stored(&id))
}

fn refused(sentence: &str) -> Error {
    Error::Refused(sentence.into())
}

impl<S: Store> Workspace<S> {
    pub(crate) fn named_template(&mut self, table: &BlockId) -> Result<Option<PageId>, Error> {
        match setting(self.table_doc(table)?, table) {
            Some(template)
                if self.page_lives(&template)?
                    && self.template_of(&template)?.as_ref() == Some(&template) =>
            {
                Ok(Some(template))
            }
            _ => Ok(None),
        }
    }

    fn has_own_tables(&mut self, template: &PageId) -> Result<bool, Error> {
        let own = self.brought(template)?;
        Ok(!own.tables.is_empty() || !own.apps.is_empty())
    }

    fn is_named(&mut self, template: &PageId) -> Result<bool, Error> {
        for entry in self.every_table()? {
            let table = Document::Table(entry.id.clone());
            let named = self.visiting(table, |w| w.named_template(&entry.id))?;
            if named.as_ref() == Some(template) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn check_named_template(
        &mut self,
        mutation: &Mutation,
        written: &Written,
    ) -> Result<(), Error> {
        let parts = [Changed::Tables, Changed::Apps];
        let Some(page) = mutation.page() else {
            return Ok(());
        };
        if !parts.iter().any(|part| written.changed.contains(part)) || !self.page_lives(page)? {
            return Ok(());
        }
        let Some(template) = self.template_of(page)? else {
            return Ok(());
        };
        match self.has_own_tables(&template)? && self.is_named(&template)? {
            true => Err(refused(OWN_TABLES)),
            false => Ok(()),
        }
    }

    pub(crate) fn write_page_template(
        &mut self,
        table: &BlockId,
        template: Option<&PageId>,
    ) -> Result<Written, Error> {
        if let Some(template) = template {
            if self.template_of(template)?.as_ref() != Some(template) {
                return Err(refused("Only a template can start the Pages of rows."));
            }
            let area = self.area_of(template)?;
            let above = model::page(self.doc(&Document::Area(area))?, template.as_str());
            let above = above.and_then(|entry| entry.parent);
            if let Some(outer) = self.template_above(above.as_ref())? {
                let own = self.table_template(table)?;
                if !self.encloses(&outer, own.as_ref())? {
                    return Err(Error::NotAllowed);
                }
            }
            if self.has_own_tables(template)? {
                return Err(refused(OWN_TABLES));
            }
        }
        let doc = self.table_doc(table)?;
        if setting(doc, table).as_ref() == template {
            return Err(Error::NoChange);
        }
        match template {
            Some(template) => set(doc, table, template)?,
            None => doc.delete(database::entry(doc, table)?, SETTING)?,
        }
        Ok(table_changed(table, None))
    }
}
