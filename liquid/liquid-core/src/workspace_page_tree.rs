use std::sync::Arc;

use automerge::ROOT;
use automerge::transaction::Transactable;

use crate::connection;
use crate::liquid_template::FROM_LIQUID;
use crate::model::{self, AREAS, PAGES, TITLE, VIEWS};
use crate::store::Store;
use crate::template::Copied;
use crate::template_read::Threads;
use crate::workspace::{Nested, Workspace, Written};
use crate::workspace_index::removed;
use crate::{
    AreaId, BlockId, BlockKind, Changed, Document, Error, Found, PageId, Place, Target, ViewId,
};

impl<S: Store> Workspace<S> {
    pub(crate) fn write_delete_page(&mut self, page: &PageId) -> Result<Written, Error> {
        let area = self.area_of(page)?;
        let pages = self.branch(&area, page)?;
        let mut written = Written::new(Document::Area(area.clone()), Changed::Pages(area.clone()));
        written.changed.push(Changed::Templates);
        let mut templates = Vec::new();
        let mut from_liquid = Vec::new();
        let doc = self.doc(&Document::Area(area.clone()))?;
        for id in &pages {
            let entry = model::live(doc, PAGES, id.as_str()).ok_or(Error::NotFound)?;
            templates.push((
                id.clone(),
                model::string(doc, &entry, TITLE).unwrap_or_default(),
            ));
            from_liquid.extend(model::string(doc, &entry, FROM_LIQUID));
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
        for source in &sources {
            written.changed.extend(self.drawn_from(source));
        }
        for id in &pages {
            self.leave_page(id, &mut written)?;
            written.index.extend(self.uncommented(id)?);
        }
        self.delete_template_automations(&pages, &mut written)?;
        self.delete_under(&area, &pages, &mut written)?;
        self.template_deleted(&templates, &mut written)?;
        for key in from_liquid {
            if self.changed_template(&key)?.is_none() {
                written.absorb(self.keep_removed(&key, true)?);
            }
        }
        Ok(written)
    }

    pub(crate) fn leave_page(&mut self, page: &PageId, written: &mut Written) -> Result<(), Error> {
        let mut apps = Vec::new();
        let mut connections = Vec::new();
        let views = match self.views(page, 0, usize::MAX) {
            Err(Error::Document(_)) if self.damaged.contains(&Document::Page(page.clone())) => {
                return self.leave_damaged_page(page, written);
            }
            views => views?,
        };
        for view in views {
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
        written.changed.extend(self.reckoned(page)?);
        let (touched, changed) = connection::disconnect(self, connections)?;
        written.touched.extend(touched);
        written.changed.extend(changed);
        written.index.extend(self.unindexed_page(page)?);
        for app in &apps {
            written.absorb(self.delete_app_tables(app)?);
        }
        Ok(())
    }

    fn leave_damaged_page(&mut self, page: &PageId, written: &mut Written) -> Result<(), Error> {
        for table in self.every_table()? {
            for (at, view) in self.table_views(&table.id)? {
                if at == *page {
                    self.table_view_removed(&table.id, &view, written)?;
                }
            }
        }
        for app in self.apps()? {
            for (view, at) in self.app_views(&app.id)? {
                if at == *page {
                    let (touched, changed, last) = self.remove_app_view(page, &view, &app.id)?;
                    written.touched.extend(touched);
                    written.changed.extend(changed);
                    if let Some(app) = last
                        && self.app_only_on(&app, page)
                    {
                        written.absorb(self.delete_app_tables(&app)?);
                    }
                }
            }
        }
        for found in [Found::Text, Found::Link, Found::Media] {
            for (id, at) in self.store.indexed_of(found)? {
                if at.as_ref() == Some(page) {
                    written.index.push(removed(found, &id));
                }
            }
        }
        for found in [Found::Page, Found::View] {
            written.index.push(removed(found, page.as_str()));
        }
        Ok(())
    }

    pub(crate) fn write_move_page(
        &mut self,
        page: &PageId,
        parent: Option<&PageId>,
        place: Place<&crate::LibraryItem>,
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
        let from = self.template_of(page)?;
        let to = self.template_above(parent)?;
        if from.as_ref() == Some(page) {
            let doc = self.doc(&Document::Area(area.clone()))?;
            let under = model::page(doc, page.as_str()).and_then(|entry| entry.parent);
            if under.as_ref() != parent {
                return Err(Error::NotAllowed);
            }
        } else if from.is_some() && from != to {
            let below = Copied {
                pages: true,
                ..Copied::default()
            };
            let pages = self.pages_copied(page, &below)?;
            let mut outside = self.outside(&pages, &below, Threads::Kept)?;
            let placed = self.under_pages(&area, &pages.into_iter().collect())?;
            outside.extend(placed.iter().map(ToString::to_string));
            if self.all_stay_in_template(&outside, to.as_ref()).is_err() {
                return Err(Error::Refused(
                    "this Page or one below it uses a Table of its template".into(),
                ));
            }
        }
        let doc = self.doc(&Document::Area(area.clone()))?;
        let map = model::top(doc, PAGES)?;
        let parent = parent.map(PageId::as_str);
        model::move_under(
            doc,
            &map,
            page.as_str(),
            parent,
            place.map(crate::LibraryItem::id),
        )?;
        Ok(Written::pages(&area))
    }

    pub(crate) fn area_holding(&mut self, map: &str, id: &str) -> Result<Option<AreaId>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let mut areas: Vec<AreaId> = model::areas(doc).into_iter().map(|area| area.id).collect();
        let hidden = model::placements(doc, AREAS).into_iter();
        let hidden = hidden.filter(|(.., deleted)| *deleted);
        areas.extend(hidden.map(|(area, ..)| AreaId::stored(&area)));
        let mut unread = None;
        for area in areas {
            match self.doc(&Document::Area(area.clone())) {
                Ok(doc) => {
                    let held = model::child(doc, &ROOT, map);
                    if held.is_some_and(|held| model::child(doc, &held, id).is_some()) {
                        return Ok(Some(area));
                    }
                }
                Err(Error::NotFound) => {}
                Err(error) => unread = Some(error),
            }
        }
        unread.map_or(Ok(None), Err)
    }

    pub(crate) fn area_with(&mut self, page: &PageId) -> Result<Option<AreaId>, Error> {
        match self.area_holding(PAGES, page.as_str()) {
            Err(_) if self.row_of(page)?.is_some() || self.was_row_page(page)? => Ok(None),
            held => held,
        }
    }

    pub(crate) fn any_page(&mut self, page: &PageId) -> Option<(AreaId, String)> {
        let area = self.area_holding(PAGES, page.as_str()).ok()??;
        let doc = self.doc(&Document::Area(area.clone())).ok()?;
        let entry = model::child(doc, &model::child(doc, &ROOT, PAGES)?, page.as_str())?;
        let title = model::string(doc, &entry, TITLE).unwrap_or_default();
        Some((area, title))
    }

    pub(crate) fn branch(&mut self, area: &AreaId, root: &PageId) -> Result<Vec<PageId>, Error> {
        if self.table_of_row_page(root)?.is_some() {
            return Ok(vec![root.clone()]);
        }
        let document = Document::Area(area.clone());
        model::live(self.doc(&document)?, PAGES, root.as_str()).ok_or(Error::NotFound)?;
        let nested = self.nested(&document);
        let mut found = vec![root.clone()];
        let mut at = 0;
        while let Some(parent) = found.get(at).cloned() {
            at += 1;
            found.extend(nested.get(&parent).into_iter().flatten().cloned());
        }
        Ok(found)
    }

    fn nested(&mut self, area: &Document) -> Arc<Nested> {
        let loaded = self.docs.get_mut(area).expect("loaded by the caller");
        let heads = (loaded.doc.pending_ops() == 0).then(|| loaded.doc.get_heads());
        if let Some((at, held)) = &loaded.nested
            && heads.as_ref() == Some(at)
        {
            return held.clone();
        }
        let mut nested = Nested::new();
        for page in model::pages(&loaded.doc) {
            if let Some(parent) = page.parent {
                nested.entry(parent).or_default().push(page.id);
            }
        }
        let nested = Arc::new(nested);
        loaded.nested = heads.map(|heads| (heads, nested.clone()));
        nested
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
