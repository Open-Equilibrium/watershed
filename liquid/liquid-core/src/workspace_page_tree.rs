use automerge::transaction::Transactable;
use automerge::{ROOT, ReadDoc};

use crate::connection;
use crate::model::{self, PAGES, PARENT, SORT, TITLE, VIEWS};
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
        let mut apps = Vec::new();
        for id in &pages {
            let views = self.views(id, 0, usize::MAX)?;
            let mut connections = Vec::new();
            for view in &views {
                match view.kind {
                    BlockKind::Database => {
                        self.table_view_removed(&view.block, &view.id, &mut written)?;
                    }
                    BlockKind::App => {
                        let (touched, changed, last) = self.remove_view(id, &view.id)?;
                        written.touched.extend(touched);
                        written.changed.extend(changed);
                        apps.extend(last);
                    }
                    _ => {
                        connections.extend(connection::of_block(
                            self.page_doc(id)?,
                            id,
                            &view.block,
                        ));
                    }
                }
            }
            let (touched, changed) = connection::disconnect(self, connections)?;
            written.touched.extend(touched);
            written.changed.extend(changed);
            written.index.push(removed(Found::Page, id.as_str()));
            written.index.extend(self.unindexed_page(id)?);
        }
        for app in &apps {
            written.absorb(self.delete_app_tables(app)?);
        }
        self.template_deleted(&templates, &mut written)?;
        Ok(written)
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
        let entry = model::live(doc, PAGES, page.as_str()).ok_or(Error::NotFound)?;
        let siblings: Vec<_> = model::sorted(doc, PAGES)
            .into_iter()
            .filter(|known| {
                known.id != page.as_str() && known.get(PARENT) == parent.map(PageId::as_str)
            })
            .collect();
        let sort = model::sort_at(&siblings, place.map(PageId::as_str))?;
        match parent {
            Some(parent) => doc.put(&entry, PARENT, parent.as_str())?,
            None if doc.get(&entry, PARENT)?.is_some() => doc.delete(&entry, PARENT)?,
            None => {}
        }
        doc.put(&entry, SORT, sort)?;
        Ok(Written::new(
            Document::Area(area.clone()),
            Changed::Pages(area),
        ))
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
        let entries = model::sorted(doc, PAGES);
        let mut found = vec![root.clone()];
        let mut at = 0;
        while let Some(parent) = found.get(at).cloned() {
            at += 1;
            found.extend(
                entries
                    .iter()
                    .filter(|entry| entry.get(PARENT) == Some(parent.as_str()))
                    .map(|entry| PageId::stored(&entry.id)),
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
