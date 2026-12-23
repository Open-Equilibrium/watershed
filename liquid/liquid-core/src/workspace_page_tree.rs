use automerge::ROOT;

use crate::connection;
use crate::model::{self, PAGES, TITLE, VIEWS};
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::workspace_index::removed;
use crate::{
    AreaId, BlockId, BlockKind, Changed, Document, Error, Found, PageId, Place, Target, ViewId,
};

impl<S: Store> Workspace<S> {
    pub(crate) fn write_delete_page(&mut self, page: &PageId) -> Result<Written, Error> {
        let area = self.area_of(page)?;
        let pages = self.branch(&area, page)?;
        let mut written = Written::new(Document::Area(area.clone()), Changed::Pages(area.clone()));
        let mut templates = Vec::new();
        let doc = self.doc(&Document::Area(area.clone()))?;
        for id in &pages {
            let entry = model::live(doc, PAGES, id.as_str()).ok_or(Error::NotFound)?;
            templates.push((
                id.clone(),
                model::string(doc, &entry, TITLE).unwrap_or_default(),
            ));
            model::mark_deleted(doc, &entry)?;
        }
        let sources = crate::source::delete_under(doc, &pages)?;
        written.index.extend(
            sources
                .iter()
                .map(|source| removed(Found::Source, source.as_str())),
        );
        let gone: Vec<Target> = pages
            .iter()
            .map(|page| Target::Page(page.clone()))
            .chain(sources.iter().map(|source| Target::Source(source.clone())))
            .collect();
        self.grants_left(&gone, &mut written)?;
        for id in &pages {
            written.index.push(removed(Found::Page, id.as_str()));
            self.leave_page(id, &mut written)?;
            written.index.extend(self.uncommented(id)?);
        }
        self.template_deleted(&templates, &mut written)?;
        Ok(written)
    }

    pub(crate) fn leave_page(&mut self, page: &PageId, written: &mut Written) -> Result<(), Error> {
        let mut apps = Vec::new();
        let mut connections = Vec::new();
        for view in self.views(page, 0, usize::MAX)? {
            match view.kind {
                BlockKind::Database => {
                    self.table_view_removed(&view.block, &view.id, written)?;
                }
                BlockKind::App => {
                    let (touched, changed, last) = self.remove_view(page, &view.id)?;
                    written.touched.extend(touched);
                    written.changed.extend(changed);
                    apps.extend(last);
                }
                _ => connections.extend(connection::of_block(
                    self.page_doc(page)?,
                    page,
                    &view.block,
                )),
            }
        }
        let (touched, changed) = connection::disconnect(self, connections)?;
        written.touched.extend(touched);
        written.changed.extend(changed);
        written.index.extend(self.unindexed_page(page)?);
        for app in &apps {
            written.absorb(self.delete_app_tables(app)?);
        }
        Ok(())
    }

    pub(crate) fn write_move_page(
        &mut self,
        page: &PageId,
        parent: Option<&PageId>,
        place: Place<&PageId>,
    ) -> Result<Written, Error> {
        let area = self.area_of(page)?;
        if let Some(parent) = parent {
            if self.area_of(parent)? != area {
                return Err(Error::NotFound);
            }
            if self.branch(&area, page)?.contains(parent) {
                return Err(Error::Nested);
            }
        }
        let doc = self.doc(&Document::Area(area.clone()))?;
        let map = model::top(doc, PAGES)?;
        let parent = parent.map(PageId::as_str);
        model::move_under(doc, &map, page.as_str(), parent, place.map(PageId::as_str))?;
        Ok(Written::pages(&area))
    }

    pub(crate) fn any_page(&mut self, page: &PageId) -> Option<(AreaId, String)> {
        for area in model::areas(self.doc(&Document::Workspace).ok()?) {
            let doc = self.doc(&Document::Area(area.id.clone())).ok()?;
            let map = model::child(doc, &ROOT, PAGES)?;
            if let Some(entry) = model::child(doc, &map, page.as_str()) {
                return Some((
                    area.id,
                    model::string(doc, &entry, TITLE).unwrap_or_default(),
                ));
            }
        }
        None
    }

    fn branch(&mut self, area: &AreaId, root: &PageId) -> Result<Vec<PageId>, Error> {
        let doc = self.doc(&Document::Area(area.clone()))?;
        model::live(doc, PAGES, root.as_str()).ok_or(Error::NotFound)?;
        let entries = model::pages(doc);
        let mut found = vec![root.clone()];
        let mut at = 0;
        while let Some(parent) = found.get(at).cloned() {
            at += 1;
            found.extend(
                entries
                    .iter()
                    .filter(|entry| entry.parent.as_ref() == Some(&parent))
                    .map(|entry| entry.id.clone()),
            );
        }
        Ok(found)
    }

    fn table_view_removed(
        &mut self,
        table: &BlockId,
        view: &ViewId,
        written: &mut Written,
    ) -> Result<(), Error> {
        let doc = match self.table_doc(table) {
            Ok(doc) => doc,
            Err(Error::NotFound) => return Ok(()),
            Err(error) => return Err(error),
        };
        if let Some(entry) = model::live(doc, VIEWS, view.as_str()) {
            model::mark_deleted(doc, &entry)?;
            written.touched.push(Document::Table(table.clone()));
            written.changed.push(Changed::Table(table.clone()));
        }
        Ok(())
    }
}
