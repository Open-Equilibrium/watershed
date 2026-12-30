use std::collections::HashSet;

use crate::store::Store;
use crate::template::{Copied, CopiedPart};
use crate::template_brought::{Becomes, Nodes, Plan};
use crate::workspace::Workspace;
use crate::{
    BlockId, BlockKind, Document, Error, Match, PageId, View, database, link_index, model,
};

struct Part {
    id: BlockId,
    app: bool,
    own: bool,
    fixed: bool,
    linked_only: bool,
    shown: Vec<(PageId, Option<BlockId>)>,
    linked: Vec<BlockId>,
}

struct Parts {
    on_pages: Vec<BlockId>,
    of_this_row: HashSet<BlockId>,
    fixed: Vec<BlockId>,
    found: Vec<Part>,
}

impl Parts {
    fn copied(&self) -> Copied {
        let own = |app| {
            let own = self.found.iter().filter(move |part| part.own);
            let own = own.filter(move |part| part.app == app);
            own.map(|part| CopiedPart {
                part: part.id.clone(),
                rows: false,
            })
        };
        Copied {
            pages: true,
            tables: own(false).collect(),
            apps: own(true).collect(),
        }
    }

    fn share_used(&mut self, plan: &Plan, tables: &HashSet<BlockId>) -> bool {
        let pages = plan.sources();
        let mut changed = false;
        for part in self.found.iter_mut().filter(|part| part.own && !part.fixed) {
            let along = |table: &BlockId| *table == part.id || tables.contains(table);
            let elsewhere = part
                .shown
                .iter()
                .any(|(page, table)| !pages.contains(page) && !table.as_ref().is_some_and(along));
            let linked = part.linked_only && !part.linked.iter().all(|by| tables.contains(by));
            if elsewhere || linked {
                part.own = false;
                changed = true;
            }
        }
        changed
    }
}

fn by_this_row(view: &View) -> bool {
    let filters = view.tabs.iter().flat_map(|tab| &tab.setup.filters);
    filters.into_iter().any(|by| by.matches == Match::ThisRow)
}

impl<S: Store> Workspace<S> {
    pub(crate) fn saved_with(&mut self, page: &PageId) -> Result<Copied, Error> {
        let area = self.area_of(page)?;
        let pages = self.branch(&area, page)?;
        let mut shown = Vec::new();
        let mut of_this_row = HashSet::new();
        for page in &pages {
            for view in self.views(page, 0, usize::MAX)? {
                if view.kind == BlockKind::App {
                    shown.push((view.block, true));
                } else {
                    shown.extend(view.tables().iter().map(|table| (table.clone(), false)));
                    if by_this_row(&view) {
                        of_this_row.extend(view.tables().iter().cloned());
                    }
                }
            }
        }
        let mut fixed = Copied::default();
        if self.template_of(page)?.is_some() {
            fixed = self.with_parts(&pages, &fixed, false, None)?;
        }
        let fixed = fixed.apps.into_iter().chain(fixed.tables);
        let mut parts = Parts {
            on_pages: shown.iter().map(|(block, _)| block.clone()).collect(),
            of_this_row,
            fixed: fixed.map(|part| part.part).collect(),
            found: Vec::new(),
        };
        for (block, app) in &shown {
            match app {
                true => self.add_app(block, &mut parts)?,
                false => self.add_table(block, false, &mut parts)?,
            }
        }
        for table in parts.fixed.clone() {
            self.add_table(&table, false, &mut parts)?;
        }
        let mut nodes = Nodes::default();
        loop {
            let with = parts.copied();
            let plan = self.plan(page, &with, &Becomes::Saved, &mut nodes)?;
            let tables = self.copied_tables(&plan.all())?.into_iter();
            if !parts.share_used(&plan, &tables.map(|(table, _)| table).collect()) {
                return Ok(with);
            }
        }
    }

    fn add_app(&mut self, app: &BlockId, parts: &mut Parts) -> Result<(), Error> {
        if parts.found.iter().any(|part| part.id == *app) {
            return Ok(());
        }
        let views = self.app_views(app)?.into_iter();
        let mut shown: Vec<PageId> = views.map(|(_, page)| page).collect();
        for (table, _) in self.owned_tables(app)? {
            shown.extend(self.table_shown_on(&table)?);
        }
        let shown = self.of_rows(shown)?;
        parts.found.push(Part {
            id: app.clone(),
            app: true,
            own: true,
            fixed: parts.fixed.contains(app),
            linked_only: false,
            shown,
            linked: Vec::new(),
        });
        Ok(())
    }

    fn table_shown_on(&mut self, table: &BlockId) -> Result<Vec<PageId>, Error> {
        let mut shown = self.table_views(table)?;
        shown.extend(self.joined_views(table)?);
        Ok(shown.into_iter().map(|(page, _)| page).collect())
    }

    fn of_rows(&mut self, pages: Vec<PageId>) -> Result<Vec<(PageId, Option<BlockId>)>, Error> {
        let mut found = Vec::new();
        for page in pages {
            let table = self.row_of(&page)?.map(|(table, _)| table);
            found.push((page, table));
        }
        Ok(found)
    }

    fn add_table(
        &mut self,
        table: &BlockId,
        linked_only: bool,
        parts: &mut Parts,
    ) -> Result<(), Error> {
        let doc = self.doc(&Document::Workspace)?;
        let Some(entry) = model::entry(doc, model::TABLES, table.as_str()) else {
            return Ok(());
        };
        let fixed = parts.fixed.contains(table);
        if entry.get(crate::app::OWNING_APP).is_some()
            || (entry.get(model::TEMPLATE).is_some() && !fixed)
            || parts.found.iter().any(|part| part.id == *table)
        {
            return Ok(());
        }
        let linked = link_index::linkers(doc, table);
        let shown = self.table_shown_on(table)?;
        let shown = self.of_rows(shown)?;
        parts.found.push(Part {
            id: table.clone(),
            app: false,
            own: fixed || !parts.of_this_row.contains(table),
            fixed,
            linked_only,
            shown,
            linked,
        });
        for link in database::link_targets(self.table_doc(table)?, table)? {
            if !parts.on_pages.contains(&link) {
                self.add_table(&link, true, parts)?;
            }
        }
        Ok(())
    }
}
