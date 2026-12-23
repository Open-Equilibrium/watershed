use std::collections::{BTreeSet, HashSet};

use automerge::ROOT;
use automerge::transaction::Transactable;

use crate::app::read_connections;
use crate::app_draft::{draft, draft_bindings};
use crate::model::{self, APPS, TABLES, TEMPLATE, TITLE, VIEWS};
use crate::order::Order;
use crate::store::Store;
use crate::template::{Copied, CopiedPart};
use crate::template_brought::Becomes;
use crate::template_read::Threads;
use crate::template_write::Spot;
use crate::workspace::{Workspace, Written};
use crate::{AreaId, BlockId, BlockKind, Document, Error, Formula, PageId, ViewId};

impl<S: Store> Workspace<S> {
    pub(crate) fn template_of(&mut self, page: &PageId) -> Result<Option<PageId>, Error> {
        if let Some(table) = self.table_of_row_page(page)? {
            return self.table_template(&table);
        }
        let area = self.area_of(page)?;
        let doc = self.doc(&Document::Area(area))?;
        let mut at = Some(page.clone());
        let mut seen = Vec::new();
        while let Some(page) = at.filter(|page| !seen.contains(page)) {
            let Some(entry) = model::page(doc, page.as_str()) else {
                break;
            };
            if entry.template {
                return Ok(Some(page));
            }
            seen.push(page);
            at = entry.parent;
        }
        Ok(None)
    }

    pub(crate) fn app_template(&mut self, app: &BlockId) -> Result<Option<PageId>, Error> {
        if let Some((table, _)) = self.owned_tables(app)?.first() {
            return self.table_template(table);
        }
        let mut shared: Option<Vec<PageId>> = None;
        for (_, page) in self.app_views(app)? {
            let own = self.template_of(&page)?;
            let around = self.around(own.as_ref())?;
            match &mut shared {
                Some(shared) => shared.retain(|template| around.contains(template)),
                None => shared = Some(around),
            }
        }
        Ok(shared.into_iter().flatten().next())
    }

    pub(crate) fn template_above(
        &mut self,
        parent: Option<&PageId>,
    ) -> Result<Option<PageId>, Error> {
        parent.map_or(Ok(None), |parent| self.template_of(parent))
    }

    pub(crate) fn is_app(&mut self, id: &str) -> Result<bool, Error> {
        Ok(model::live(self.doc(&Document::Workspace)?, APPS, id).is_some())
    }

    pub(crate) fn app_uses(&mut self, app: &BlockId) -> Result<Vec<BlockId>, Error> {
        let owned = self.owned_tables(app)?.into_iter().map(|(table, _)| table);
        let mut tables: Vec<BlockId> = owned.collect();
        let doc = self.app_doc(app)?;
        tables.extend(read_connections(doc, &ROOT).into_values());
        if let Some(draft) = draft(doc) {
            tables.extend(draft_bindings(doc, &draft).into_values());
        }
        Ok(tables)
    }

    pub(crate) fn table_template(&mut self, table: &BlockId) -> Result<Option<PageId>, Error> {
        let entry = model::entry(self.doc(&Document::Workspace)?, TABLES, table.as_str());
        Ok(entry.and_then(|entry| entry.get(TEMPLATE).map(PageId::stored)))
    }

    pub(crate) fn part_template(&mut self, part: &BlockId) -> Result<Option<PageId>, Error> {
        match self.is_app(part.as_str())? {
            true => self.app_template(part),
            false => self.table_template(part),
        }
    }

    pub(crate) fn stays_in_template(
        &mut self,
        table: &BlockId,
        owner: Option<&PageId>,
    ) -> Result<(), Error> {
        match self.table_template(table)? {
            Some(template) if !self.encloses(&template, owner)? => Err(Error::NotAllowed),
            _ => Ok(()),
        }
    }

    pub(crate) fn all_stay_in_template(
        &mut self,
        used: &BTreeSet<String>,
        owner: Option<&PageId>,
    ) -> Result<(), Error> {
        for id in used {
            let block = BlockId::stored(id);
            let tables = match self.is_app(id)? {
                true => self.app_uses(&block)?,
                false => vec![block],
            };
            for table in tables {
                self.stays_in_template(&table, owner)?;
            }
        }
        Ok(())
    }

    pub(crate) fn formula_stays_in_template(
        &mut self,
        formula: &str,
        owner: Option<&PageId>,
    ) -> Result<(), Error> {
        let Ok(parsed) = Formula::parse(formula) else {
            return Ok(());
        };
        let used = parsed.references().flat_map(|known| known.ids()).cloned();
        self.all_stay_in_template(&used.collect(), owner)
    }

    pub(crate) fn duplicated(
        &mut self,
        page: &PageId,
        template: bool,
        with: &Copied,
    ) -> Result<(Copied, Becomes), Error> {
        Ok(match self.template_of(page)? {
            Some(own) if own == *page => {
                let area = self.area_of(page)?;
                let doc = self.doc(&Document::Area(area))?;
                let parent = model::page(doc, page.as_str()).and_then(|entry| entry.parent);
                let within = self.template_above(parent.as_ref())?;
                (self.brought(page)?, Becomes::Template(within))
            }
            Some(_) if template => {
                let with = self.with_template_parts(page, with, false, None)?;
                (with, Becomes::Template(None))
            }
            _ if template => (with.clone(), Becomes::Template(None)),
            within => (with.clone(), Becomes::Page(within)),
        })
    }

    pub(crate) fn with_template_parts(
        &mut self,
        page: &PageId,
        with: &Copied,
        rows: bool,
        within: Option<&PageId>,
    ) -> Result<Copied, Error> {
        let mut with = with.clone();
        loop {
            let alone = Becomes::Alone;
            let id = PageId::new()?;
            let parts = self.read_definition(page, &with, Threads::LeftOut, id, &alone)?;
            let mut more = Copied::default();
            for id in &parts.outside {
                let part = CopiedPart {
                    part: BlockId::stored(id),
                    rows,
                };
                match self.part_template(&part.part)? {
                    Some(template) if !self.encloses(&template, within)? => {}
                    _ => continue,
                }
                match self.is_app(id)? {
                    true => more.apps.push(part),
                    false => more.tables.push(part),
                }
            }
            if more == Copied::default() {
                return Ok(with);
            }
            with.add(&more);
        }
    }

    pub(crate) fn shown_with(
        &mut self,
        template: &PageId,
        within: Option<&PageId>,
    ) -> Result<Copied, Error> {
        let mut with = self.with_template_parts(template, &Copied::default(), true, within)?;
        for parts in [&mut with.tables, &mut with.apps] {
            for part in std::mem::take(parts) {
                let own = self.part_template(&part.part)?;
                if self.encloses(template, own.as_ref())? {
                    parts.push(part);
                }
            }
        }
        Ok(with)
    }

    pub(crate) fn pages_of_template(&mut self, template: &PageId) -> Result<Vec<PageId>, Error> {
        let area = self.area_of(template)?;
        let mut pages = self.branch(&area, template)?;
        let branch: HashSet<PageId> = pages.iter().cloned().collect();
        for table in self.every_table()? {
            if table.template.is_some_and(|own| branch.contains(&own)) {
                pages.extend(self.written_row_pages(&table.id)?);
            }
        }
        Ok(pages)
    }

    pub(crate) fn brought(&mut self, template: &PageId) -> Result<Copied, Error> {
        if self.template_of(template)?.as_ref() != Some(template) {
            return Ok(Copied::default());
        }
        let all = |parts: Vec<BlockId>| {
            let part = |part| CopiedPart { part, rows: true };
            parts.into_iter().map(part).collect()
        };
        let area = self.area_of(template)?;
        let branch = self.branch(&area, template)?;
        let branch: HashSet<&str> = branch.iter().map(PageId::as_str).collect();
        let inside = |own: &str| branch.contains(own);
        let tables = model::sorted(self.doc(&Document::Workspace)?, TABLES)
            .into_iter()
            .filter(|entry| {
                entry.get(TEMPLATE).is_some_and(inside)
                    && entry.get(crate::app::OWNING_APP).is_none()
            })
            .map(|entry| BlockId::stored(&entry.id))
            .collect();
        let pages = self.pages_of_template(template)?;
        let mut seen = HashSet::new();
        let mut apps = Vec::new();
        for page in &pages {
            for view in self.views(page, 0, usize::MAX)? {
                if view.kind == BlockKind::App && seen.insert(view.block.clone()) {
                    let own = self.app_template(&view.block)?;
                    if self.encloses(template, own.as_ref())? {
                        apps.push(view.block);
                    }
                }
            }
        }
        Ok(Copied {
            pages: true,
            tables: all(tables),
            apps: all(apps),
        })
    }

    pub(crate) fn write_duplicate_page(
        &mut self,
        page: &PageId,
        template: bool,
        with: &Copied,
        id: Option<&PageId>,
    ) -> Result<Written, Error> {
        let area = self.area_of(page)?;
        let id = id.map_or_else(PageId::new, |id| Ok(id.clone()))?;
        let doubled = self.template_of(page)?.as_ref() == Some(page);
        let (own, becomes) = self.duplicated(page, template, with)?;
        let template = template || doubled;
        let threads = match template {
            true => Threads::LeftOut,
            false => Threads::Kept,
        };
        let mut parts = self.read_definition(page, &own, threads, id, &becomes)?;
        let beside = (doubled || !template).then_some(page);
        let mut parent = None;
        if beside.is_some() {
            let doc = self.doc(&Document::Area(area.clone()))?;
            let entry = model::page(doc, page.as_str()).ok_or(Error::NotFound)?;
            parts.pages[0].title = format!("{} copy", entry.title);
            parent = entry.parent;
        }
        let spot = Spot::Page {
            area: &area,
            parent: parent.as_ref(),
            after: beside,
            template,
        };
        self.write_definition(parts, spot)
    }

    pub(crate) fn create_page_from(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        template: &PageId,
        title: Option<&str>,
        id: Option<&PageId>,
    ) -> Result<Written, Error> {
        let id = id.map_or_else(PageId::new, |id| Ok(id.clone()))?;
        let within = self.template_above(parent)?;
        let copying = self.copies_of(template, within, false)?;
        let mut parts = self.template_definition(copying, id)?;
        if let Some(title) = title {
            parts.pages[0].title = title.to_owned();
        }
        let spot = Spot::Page {
            area,
            parent,
            after: None,
            template: false,
        };
        self.write_definition(parts, spot)
    }

    pub(crate) fn write_template_tables(
        &mut self,
        template: &PageId,
        with: &Copied,
    ) -> Result<Written, Error> {
        if self.template_of(template)?.as_ref() != Some(template) {
            return Err(Error::NotAllowed);
        }
        if with.tables.is_empty() && with.apps.is_empty() {
            return Err(Error::NoChange);
        }
        for table in &with.tables {
            if self.table_template(&table.part)?.is_some() {
                return Err(Error::NotAllowed);
            }
        }
        let mut all = self.brought(template)?;
        if with
            .apps
            .iter()
            .any(|app| all.apps.iter().any(|own| own.part == app.part))
        {
            return Err(Error::NotAllowed);
        }
        let old: Vec<BlockId> = all.tables.iter().map(|own| own.part.clone()).collect();
        all.add(with);
        let area = self.area_of(template)?;
        let pages = self.branch(&area, template)?;
        let becomes = Becomes::Same(template.clone());
        let id = template.clone();
        let parts = self.read_definition(template, &all, Threads::LeftOut, id, &becomes)?;
        let mut protected = Vec::new();
        for part in &parts.renamed {
            let table = BlockId::stored(&part.old);
            if self.table_template(&table)?.is_some() {
                let held = self.table_protection(&table)?;
                protected.push((BlockId::stored(&part.new), held));
            }
        }
        let mut written = Written::default();
        self.delete_template_automations(&pages, &mut written)?;
        written.absorb(self.write_definition(parts, Spot::InPlace { template })?);
        for table in &old {
            written.absorb(self.write_delete_table(table)?);
        }
        for (table, held) in &protected {
            written.absorb(self.protect_as(table, held)?);
        }
        Ok(written)
    }

    pub(crate) fn write_insert_template(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        template: &PageId,
    ) -> Result<Written, Error> {
        let copying = self.copies_onto(page, template)?;
        let parts = self.template_definition(copying, page.clone())?;
        let written = self.write_definition(parts, Spot::Within { page, after })?;
        Ok(Written {
            created: None,
            ..written
        })
    }

    pub(crate) fn write_copy_block(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        source: &PageId,
        view: &ViewId,
    ) -> Result<Written, Error> {
        let shown = self.view(source, view)?.ok_or(Error::NotFound)?;
        if shown.kind == BlockKind::Database && shown.joined.is_none() {
            return Err(Error::WrongKind);
        }
        let mut parts = self.read_view(source, shown, page.clone())?;
        let doc = &mut parts.pages[0].doc;
        for view in Order::read(doc).window(0, usize::MAX) {
            if !view.title.is_empty() {
                let entry = model::live(doc, VIEWS, view.id.as_str()).ok_or(Error::NotFound)?;
                doc.put(&entry, TITLE, format!("{} copy", view.title))?;
            }
        }
        self.write_definition(parts, Spot::Within { page, after })
    }
}
