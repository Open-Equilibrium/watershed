use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT};

use crate::connection::{self, Connection};
use crate::model::{self, AREA, BLOCKS, ICON, PAGE, SORT, TEMPLATE, TITLE, VIEWS};
use crate::order::Order;
use crate::store::Store;
use crate::template::{AppPart, Definition, Names, PagePart, RowPart};
use crate::template_read::keep_origins;
use crate::workspace::{Loaded, Workspace, Written};
use crate::workspace_index::page_entry;
use crate::{
    AreaId, BlockId, BlockKind, Changed, Created, Document, Error, PageId, View, ViewId, patch,
};

#[derive(Clone, Copy)]
pub(crate) enum Spot<'a> {
    Page {
        area: &'a AreaId,
        parent: Option<&'a PageId>,
        after: Option<&'a PageId>,
        template: bool,
    },
    Within {
        page: &'a PageId,
        after: Option<&'a ViewId>,
    },
    InPlace {
        template: &'a PageId,
    },
}

fn free(name: &str, taken: &[String]) -> String {
    let mut free = name.to_owned();
    let mut next = 2;
    while !name.is_empty() && taken.contains(&free) {
        free = format!("{name} {next}");
        next += 1;
    }
    free
}

impl<S: Store> Workspace<S> {
    pub(crate) fn write_definition(
        &mut self,
        parts: Definition,
        spot: Spot,
    ) -> Result<Written, Error> {
        let mut pages = parts.pages.into_iter();
        let mut root = pages.next().ok_or(Error::NotFound)?;
        let mut placed: Vec<(PageId, Vec<View>)> = Vec::new();
        let (area, owner, mut written) = match spot {
            Spot::Page {
                area,
                parent,
                after,
                template,
            } => {
                let owner = match (template, parent) {
                    (true, _) => Some(root.id.clone()),
                    (false, Some(parent)) => self.template_of(parent)?,
                    (false, None) => None,
                };
                if template {
                    keep_origins(&mut root.doc, &parts.renamed)?;
                }
                let id = root.id.clone();
                let written = self.hold_page(area, parent, after, root, template)?;
                placed.push((id.clone(), self.views(&id, 0, usize::MAX)?));
                (area.clone(), owner, written)
            }
            Spot::Within { page, after } => {
                let views = self.place_views(page, after, &root.doc)?;
                let mut written = Written::views(page);
                written.created = views.first().map(|view| Created::Block {
                    block: view.block.clone(),
                    view: view.id.clone(),
                });
                placed.push((page.clone(), views));
                (self.area_of(page)?, self.template_of(page)?, written)
            }
            Spot::InPlace { template } => {
                keep_origins(self.page_doc(template)?, &parts.renamed)?;
                let written = self.replace_views(root, &mut placed)?;
                (self.area_of(template)?, Some(template.clone()), written)
            }
        };
        self.all_stay_in_template(&parts.outside, owner.as_ref())?;
        for mut part in pages {
            if matches!(spot, Spot::InPlace { .. }) && self.page_lives(&part.id)? {
                written.absorb(self.replace_views(part, &mut placed)?);
                continue;
            }
            let template = part.template;
            let mut parent = part.parent.clone();
            if template && parent.is_none() {
                parent.clone_from(&owner);
                if owner.is_none() {
                    part.title = self.free_template_title(&part.title)?;
                }
            }
            let id = part.id.clone();
            written.absorb(self.hold_page(&area, parent.as_ref(), None, part, template)?);
            placed.push((id.clone(), self.views(&id, 0, usize::MAX)?));
        }
        let mut tables = Vec::new();
        let mut filled = Vec::new();
        for mut part in parts.tables {
            let owner = part.template.clone().or_else(|| owner.clone());
            if owner.is_none() && part.app.is_none() {
                part.name = self.free_name(&part.name)?;
            }
            let pages = std::mem::take(&mut part.pages);
            let (table, made) = self.write_new_table(&area, part, owner.as_ref())?;
            written.absorb(made);
            self.hold_new(&mut written);
            filled.append(&mut self.place_row_pages(&table, pages, &mut written)?);
            tables.push(table);
        }
        for app in parts.apps {
            written.absorb(self.hold_app(&area, app)?);
        }
        let came_with = placed.first().filter(|_| owner.is_none());
        self.write_automations(
            parts.automations,
            &parts.area,
            &area,
            came_with.map(|(page, _)| page),
            &mut written,
        )?;
        placed.append(&mut filled);
        self.show_placed(&placed, &mut written)?;
        for table in &tables {
            written.index.extend(self.row_writes(table, None)?);
        }
        Ok(written)
    }

    pub(crate) fn place_row_pages(
        &mut self,
        table: &BlockId,
        pages: Vec<RowPart>,
        written: &mut Written,
    ) -> Result<Vec<(PageId, Vec<View>)>, Error> {
        let mut placed = Vec::new();
        for part in pages {
            let page = self.row_page(table, &part.row)?;
            let views = self.place_views(&page, None, &part.doc)?;
            written.touched.push(Document::Page(page.clone()));
            written.changed.push(Changed::Views(page.clone()));
            placed.push((page, views));
        }
        Ok(placed)
    }

    pub(crate) fn show_placed(
        &mut self,
        placed: &[(PageId, Vec<View>)],
        written: &mut Written,
    ) -> Result<(), Error> {
        let mut connections = Vec::new();
        for (page, views) in placed {
            self.show_views(page, views, written, &mut connections)?;
        }
        let (touched, changed) = connection::connect(self, connections)?;
        written.touched.extend(touched);
        written.changed.extend(changed);
        for (page, _) in placed {
            written.absorb(self.register_page_apps(page)?);
        }
        Ok(())
    }

    fn replace_views(
        &mut self,
        part: PagePart,
        placed: &mut Vec<(PageId, Vec<View>)>,
    ) -> Result<Written, Error> {
        let page = part.id;
        let old = self.views(&page, 0, usize::MAX)?;
        let views = self.place_views(&page, None, &part.doc)?;
        placed.push((page.clone(), views));
        match (old.first(), old.last()) {
            (Some(first), Some(last)) => self.write_remove_views(&page, &first.id, &last.id),
            _ => Ok(Written::views(&page)),
        }
    }

    pub(crate) fn hold_new(&mut self, written: &mut Written) {
        for (document, doc) in written.new.drain(..) {
            self.docs.insert(document, Loaded::new(doc, 0));
        }
    }

    fn free_name(&mut self, name: &str) -> Result<String, Error> {
        let taken = self.tables()?.into_iter().map(|table| table.name);
        Ok(free(name, &taken.collect::<Vec<_>>()))
    }

    fn free_template_title(&mut self, title: &str) -> Result<String, Error> {
        let taken = self.templates()?.into_iter().map(|entry| entry.title);
        Ok(free(title, &taken.collect::<Vec<_>>()))
    }

    fn hold_page(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        after: Option<&PageId>,
        part: PagePart,
        template: bool,
    ) -> Result<Written, Error> {
        let mut fields = vec![(TITLE, part.title.as_str())];
        if !part.icon.is_empty() {
            fields.push((ICON, &part.icon));
        }
        if template {
            fields.push((TEMPLATE, "true"));
        }
        let (id, _, mut written) = self.new_page(area, parent, after, &fields, Some(&part.id))?;
        written.index.push(page_entry(&id, &part.title));
        written.changed.push(Changed::Views(id.clone()));
        self.docs
            .insert(Document::Page(id), Loaded::new(part.doc, 0));
        Ok(written)
    }

    fn place_views(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        part: &AutoCommit,
    ) -> Result<Vec<View>, Error> {
        let views = Order::read(part).window(0, usize::MAX);
        let same = Names::default();
        let (doc, order) = self.page(page)?;
        let mut after = after.cloned();
        for view in &views {
            if let Some(from) = model::live(part, BLOCKS, view.block.as_str())
                && model::live(doc, BLOCKS, view.block.as_str()).is_none()
            {
                let to = model::insert(doc, BLOCKS, view.block.as_str(), &[])?;
                patch::copy(part, &from, doc, &to, &same)?;
            }
            let sort = order.key_after(after.as_ref())?;
            let from = model::live(part, VIEWS, view.id.as_str()).ok_or(Error::NotFound)?;
            let to = model::insert(doc, VIEWS, view.id.as_str(), &[])?;
            patch::copy(part, &from, doc, &to, &same)?;
            doc.put(&to, SORT, sort.as_str())?;
            order.insert(sort, view.clone());
            after = Some(view.id.clone());
        }
        Ok(views)
    }

    fn hold_app(&mut self, area: &AreaId, mut part: AppPart) -> Result<Written, Error> {
        part.doc.put(ROOT, AREA, area.as_str())?;
        self.docs
            .insert(Document::App(part.id.clone()), Loaded::new(part.doc, 0));
        Ok(Written::app(&part.id))
    }

    fn show_views(
        &mut self,
        page: &PageId,
        views: &[View],
        written: &mut Written,
        connections: &mut Vec<Connection>,
    ) -> Result<(), Error> {
        for view in views {
            let shown = |doc: &mut AutoCommit| {
                model::insert(doc, VIEWS, view.id.as_str(), &[(PAGE, page.as_str())])
            };
            let block: &BlockId = &view.block;
            match view.kind {
                BlockKind::Database => {
                    shown(self.table_doc(block)?)?;
                    written.touched.push(Document::Table(block.clone()));
                    written.changed.push(Changed::Table(block.clone()));
                }
                BlockKind::App => {
                    shown(self.app_doc(block)?)?;
                    written.touched.push(Document::App(block.clone()));
                    written.changed.push(Changed::App(block.clone()));
                }
                _ => {
                    written
                        .changed
                        .push(Changed::Block(page.clone(), block.clone()));
                    connections.extend(connection::of_block(self.page_doc(page)?, page, block));
                }
            }
        }
        Ok(())
    }
}
