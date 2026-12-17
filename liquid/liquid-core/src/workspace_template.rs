use std::collections::HashMap;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ReadDoc, Value};

use crate::model::{
    self, APP, BLOCK, BLOCKS, ICON, PAGE, PAGES, PARENT, SORT, TEMPLATE, TITLE, VIEWS,
};
use crate::order::Order;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::workspace_page::add_view;
use crate::{
    AreaId, BlockId, BlockKind, Changed, Created, Document, Error, PageId, View, ViewId, connection,
};

impl<S: Store> Workspace<S> {
    pub(crate) fn write_duplicate_page(
        &mut self,
        page: &PageId,
        template: bool,
        id: Option<&PageId>,
    ) -> Result<Written, Error> {
        let area = self.area_of(page)?;
        let area_doc = self.doc(&Document::Area(area.clone()))?;
        let entry = model::live(area_doc, PAGES, page.as_str()).ok_or(Error::NotFound)?;
        let field = |key| model::string(area_doc, &entry, key).unwrap_or_default();
        let (title, icon) = (field(TITLE), field(ICON));
        let parent = model::string(area_doc, &entry, PARENT).map(|parent| PageId::stored(&parent));
        if template {
            return self.copy_page(&area, None, None, page, (&title, &icon), true, id);
        }
        let title = format!("{title} copy");
        self.copy_page(
            &area,
            parent.as_ref(),
            Some(page),
            page,
            (&title, &icon),
            false,
            id,
        )
    }

    pub(crate) fn write_create_page_from(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        template: &PageId,
        id: Option<&PageId>,
    ) -> Result<Written, Error> {
        self.create_page_from(area, parent, template, None, id)
    }

    pub(crate) fn create_page_from(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        template: &PageId,
        title: Option<&str>,
        id: Option<&PageId>,
    ) -> Result<Written, Error> {
        let from = self.area_of(template)?;
        let area_doc = self.doc(&Document::Area(from))?;
        let entry = model::live(area_doc, PAGES, template.as_str()).ok_or(Error::NotFound)?;
        let base = model::string(area_doc, &entry, TITLE).unwrap_or_default();
        let icon = model::string(area_doc, &entry, ICON).unwrap_or_default();
        let title = title.unwrap_or(base.as_str());
        self.copy_page(area, parent, None, template, (title, &icon), false, id)
    }

    pub(crate) fn write_insert_template(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        template: &PageId,
    ) -> Result<Written, Error> {
        self.area_of(template)?;
        let mut written = Written::views(page);
        self.copy_views(template, page, after.cloned(), &mut written)?;
        written.touched.sort_by_key(Document::key);
        written.touched.dedup();
        Ok(written)
    }

    #[allow(clippy::too_many_arguments)]
    fn copy_page(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        after: Option<&PageId>,
        from: &PageId,
        (title, icon): (&str, &str),
        template: bool,
        id: Option<&PageId>,
    ) -> Result<Written, Error> {
        let id = self.fresh_id(id, Document::Page, PageId::new)?;
        let area_doc = self.doc(&Document::Area(area.clone()))?;
        if let Some(parent) = parent {
            model::live(area_doc, PAGES, parent.as_str()).ok_or(Error::NotFound)?;
        }
        let siblings: Vec<_> = model::sorted(area_doc, PAGES)
            .into_iter()
            .filter(|entry| entry.get(PARENT) == parent.map(PageId::as_str))
            .collect();
        let after = after
            .map(PageId::as_str)
            .or_else(|| siblings.last().map(|entry| entry.id.as_str()));
        let sort = model::sort_after(&siblings, after)?;
        let mut fields = vec![(TITLE, title), (SORT, &sort)];
        if let Some(parent) = parent {
            fields.push((PARENT, parent.as_str()));
        }
        if !icon.is_empty() {
            fields.push((ICON, icon));
        }
        if template {
            fields.push((TEMPLATE, "true"));
        }
        model::insert(area_doc, PAGES, id.as_str(), &fields)?;
        let mut doc = model::document(&self.device);
        model::create_maps(&mut doc, &[BLOCKS, VIEWS])?;
        self.docs.insert(
            Document::Page(id.clone()),
            crate::workspace::Loaded::new(doc, 0),
        );
        let mut written = Written::new(Document::Area(area.clone()), Changed::Pages(area.clone()));
        written.touched.push(Document::Page(id.clone()));
        if let Err(error) = self.copy_views(from, &id, None, &mut written) {
            self.docs.remove(&Document::Page(id.clone()));
            return Err(error);
        }
        written.created = Some(Created::Page(id));
        written.touched.sort_by_key(Document::key);
        written.touched.dedup();
        Ok(written)
    }

    fn copy_views(
        &mut self,
        from: &PageId,
        to: &PageId,
        after: Option<ViewId>,
        written: &mut Written,
    ) -> Result<(), Error> {
        let source = self.page_doc(from)?.clone();
        let views = Order::read(&source).window(0, usize::MAX);
        self.copy_listed(&source, from, to, views, after, written)?;
        Ok(())
    }

    pub(crate) fn write_copy_block(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        source: &PageId,
        view: &ViewId,
    ) -> Result<Written, Error> {
        let from = self.page_doc(source)?.clone();
        let shown = Order::read(&from)
            .window(0, usize::MAX)
            .into_iter()
            .find(|candidate| candidate.id == *view)
            .ok_or(Error::NotFound)?;
        if shown.kind == BlockKind::Database {
            return Err(Error::WrongKind);
        }
        if shown.kind == BlockKind::App {
            let title = if shown.title.is_empty() {
                String::new()
            } else {
                format!("{} copy", shown.title)
            };
            return self.write_duplicate_app(page, after, &shown.block, &title);
        }
        let mut written = Written::views(page);
        let made = self.copy_listed(
            &from,
            source,
            page,
            vec![shown],
            after.cloned(),
            &mut written,
        )?;
        let (doc, order) = self.page(page)?;
        for (_, view) in &made {
            let entry = model::live(doc, VIEWS, view.as_str()).ok_or(Error::NotFound)?;
            if let Some(title) = model::string(doc, &entry, TITLE).filter(|title| !title.is_empty())
            {
                let copied = format!("{title} copy");
                doc.put(&entry, TITLE, copied.as_str())?;
                order.set_title(view, &copied);
            }
        }
        written.absorb(self.register_page_apps(page)?);
        written.created = made.first().map(|(block, view)| Created::Block {
            block: block.clone(),
            view: view.clone(),
        });
        written.touched.sort_by_key(Document::key);
        written.touched.dedup();
        Ok(written)
    }

    fn copy_listed(
        &mut self,
        source: &AutoCommit,
        from: &PageId,
        to: &PageId,
        views: Vec<View>,
        mut after: Option<ViewId>,
        written: &mut Written,
    ) -> Result<Vec<(BlockId, ViewId)>, Error> {
        let mut ids: Vec<(String, String)> = vec![(from.to_string(), to.to_string())];
        let mut blocks: HashMap<BlockId, BlockId> = HashMap::new();
        let mut tables = Vec::new();
        let mut apps = Vec::new();
        let mut copied = Vec::new();
        let mut made_views = Vec::new();
        let mut connections = Vec::new();
        {
            let (doc, order) = self.page(to)?;
            for view in &views {
                let block = if matches!(view.kind, BlockKind::Database | BlockKind::App) {
                    view.block.clone()
                } else if let Some(made) = blocks.get(&view.block) {
                    made.clone()
                } else {
                    let made = BlockId::new()?;
                    let entry =
                        model::live(source, BLOCKS, view.block.as_str()).ok_or(Error::NotFound)?;
                    let target = model::insert(doc, BLOCKS, made.as_str(), &[])?;
                    crate::patch::copy(source, &entry, doc, &target)?;
                    ids.push((view.block.to_string(), made.to_string()));
                    blocks.insert(view.block.clone(), made.clone());
                    copied.push((made.clone(), target));
                    made
                };
                let sort = order.key_after(after.as_ref())?;
                let made = add_view(doc, order, sort, &block, view.kind.clone(), None)?;
                let entry = model::live(source, VIEWS, view.id.as_str()).ok_or(Error::NotFound)?;
                let target = model::live(doc, VIEWS, made.as_str()).ok_or(Error::NotFound)?;
                copy_fields(source, &entry, doc, &target, &[BLOCK, APP, SORT])?;
                if view.kind == BlockKind::Database {
                    tables.push((block.clone(), made.clone()));
                } else if view.kind == BlockKind::App {
                    apps.push((block.clone(), made.clone()));
                }
                made_views.push((block, made.clone()));
                after = Some(made);
            }
            for (block, target) in &copied {
                remap(doc, target, &ids)?;
                written
                    .changed
                    .push(Changed::Block(to.clone(), block.clone()));
            }
            for (block, _) in &copied {
                connections.extend(connection::of_block(doc, to, block));
            }
        }
        let (touched, changed) = connection::connect(self, connections)?;
        written.touched.extend(touched);
        written.changed.extend(changed);
        if let Some(loaded) = self.docs.get_mut(&Document::Page(to.clone())) {
            loaded.order = None;
        }
        for (table, view) in tables {
            let doc = self.table_doc(&table)?;
            model::insert(doc, VIEWS, view.as_str(), &[(PAGE, to.as_str())])?;
            written.touched.push(Document::Table(table.clone()));
            written.changed.push(Changed::Table(table));
        }
        for (app, view) in apps {
            let doc = self.app_doc(&app)?;
            model::insert(doc, VIEWS, view.as_str(), &[(PAGE, to.as_str())])?;
            written.touched.push(Document::App(app.clone()));
            written.changed.push(Changed::App(app));
        }
        written.touched.push(Document::Page(to.clone()));
        written.changed.push(Changed::Views(to.clone()));
        written.absorb(self.register_page_apps(to)?);
        Ok(made_views)
    }
}

fn copy_fields(
    source: &AutoCommit,
    from: &ObjId,
    target: &mut AutoCommit,
    to: &ObjId,
    skip: &[&str],
) -> Result<(), Error> {
    for item in source.map_range(from, ..) {
        let key = item.key.to_string();
        if skip.contains(&key.as_str()) {
            continue;
        }
        let child = item.id();
        match item.value.into_value() {
            Value::Object(kind) => {
                let made = target.put_object(to, key.as_str(), kind)?;
                crate::patch::copy(source, &child, target, &made)?;
            }
            Value::Scalar(scalar) => target.put(to, key.as_str(), scalar.into_owned())?,
        }
    }
    Ok(())
}

pub(crate) fn remap(
    doc: &mut AutoCommit,
    obj: &ObjId,
    ids: &[(String, String)],
) -> Result<(), Error> {
    let swap = |text: &str| {
        ids.iter().fold(text.to_string(), |text, (old, new)| {
            text.replace(old.as_str(), new)
        })
    };
    match doc.object_type(obj)? {
        ObjType::Map | ObjType::Table => {
            let items: Vec<_> = doc
                .map_range(obj, ..)
                .map(|item| (item.key.to_string(), item.id(), item.value.into_value()))
                .collect();
            for (key, child, value) in items {
                match value {
                    Value::Object(_) => remap(doc, &child, ids)?,
                    Value::Scalar(scalar) => {
                        if let Some(text) = scalar.as_str()
                            && swap(text) != text
                        {
                            doc.put(obj, key.as_str(), swap(text))?;
                        }
                    }
                }
            }
        }
        ObjType::List => {
            let items: Vec<_> = doc
                .list_range(obj, ..)
                .map(|item| (item.id(), item.value.into_value()))
                .collect();
            for (at, (child, value)) in items.into_iter().enumerate() {
                match value {
                    Value::Object(_) => remap(doc, &child, ids)?,
                    Value::Scalar(scalar) => {
                        if let Some(text) = scalar.as_str()
                            && swap(text) != text
                        {
                            doc.put(obj, at, swap(text))?;
                        }
                    }
                }
            }
        }
        ObjType::Text => {}
    }
    Ok(())
}
