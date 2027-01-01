use crate::store::Store;
use crate::template_automation::asked;
use crate::{
    BlockId, BlockKind, Cell, ChartSource, Document, Error, Filter, Permission, Tab, TabTarget,
    Workspace, chart, tab,
};

impl<S: Store> Workspace<S> {
    pub(crate) fn restore_filters(&mut self, documents: &[Document]) -> Result<(), Error> {
        let table = |block: &BlockId| TabTarget::Table {
            block: block.clone(),
        };
        for document in documents {
            match document {
                Document::Table(block) if self.table_name(block)?.is_some() => {
                    let tabs = self.own_tabs(block)?;
                    self.restore_tab_filters(table(block), tabs)?;
                }
                Document::Page(page) => {
                    for view in self.views(page, 0, usize::MAX)? {
                        if view.kind == BlockKind::Database {
                            self.restore_tab_filters((page.clone(), view.id).into(), view.tabs)?;
                        } else if view.kind == BlockKind::Chart
                            && let Some(mut setup) =
                                chart::stored(self.page_doc(page)?, &view.block)
                            && let Some(ChartSource::Table(block)) = &setup.source
                            && self.trim_links(&table(block), &mut setup.filters)?
                        {
                            chart::store(self.page_doc(page)?, &view.block, &setup)?;
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn restore_tab_filters(&mut self, target: TabTarget, tabs: Vec<Tab>) -> Result<(), Error> {
        for tab in tabs {
            let mut setup = tab.setup.clone();
            if self.trim_links(&target, &mut setup.filters)? {
                self.edit_tabs(&target, |doc, entry| {
                    tab::set(doc, entry, &tab.id, &tab.setup, &setup)?;
                    Ok(None)
                })?;
            }
        }
        Ok(())
    }

    fn trim_links(&mut self, target: &TabTarget, filters: &mut Vec<Filter>) -> Result<bool, Error> {
        if !filters
            .iter()
            .any(|f| matches!(f.matches.named(), Some(Cell::Links(_))))
        {
            return Ok(false);
        }
        let database = match self.tabs_database(target) {
            Err(Error::NotFound) => return Ok(false),
            other => other?,
        };
        let mut changed = false;
        for mut filter in std::mem::take(filters) {
            if let Some(Cell::Links(rows)) = asked(&mut filter.matches)
                && !rows.is_empty()
                && let Ok(field) = database.field(&filter.field)
                && let Some(table) = &field.link
            {
                for row in std::mem::take(rows) {
                    if self.reads_row(&Permission::Owner, table, &row)? {
                        rows.push(row);
                    } else {
                        changed = true;
                    }
                }
                if rows.is_empty() {
                    continue;
                }
            }
            filters.push(filter);
        }
        Ok(changed)
    }
}
