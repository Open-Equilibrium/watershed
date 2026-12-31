use automerge::AutoCommit;
use automerge::transaction::Transactable;

use crate::drawing;
use crate::id::taken;
use crate::model::{
    self, APP, AREAS, BLOCK, BLOCKS, KIND, LANGUAGE, NAME, PAGES, SORT, TABLE, TEXT, TITLE, VIEWS,
};
use crate::order::Order;
use crate::root_map;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::{
    AreaId, AttachmentId, BlockId, BlockKind, Changed, Created, Document, Error, Media, PageId,
    Place, View, ViewId,
};

pub(crate) fn fresh_view(order: &Order, requested: Option<&ViewId>) -> Result<ViewId, Error> {
    let Some(id) = requested else {
        return ViewId::new();
    };
    if order.view(id).is_some() {
        Err(taken())
    } else {
        Ok(id.clone())
    }
}

pub(crate) fn add_view(
    doc: &mut AutoCommit,
    order: &mut Order,
    sort: String,
    block: &BlockId,
    kind: BlockKind,
    requested: Option<&ViewId>,
) -> Result<ViewId, Error> {
    let view = fresh_view(order, requested)?;
    let field = match kind {
        BlockKind::App => APP,
        BlockKind::Database => TABLE,
        _ => BLOCK,
    };
    model::insert(
        doc,
        VIEWS,
        view.as_str(),
        &[(field, block.as_str()), (SORT, &sort)],
    )?;
    let placed = View {
        id: view.clone(),
        block: block.clone(),
        title: String::new(),
        kind,
        tabs: Vec::new(),
        joined: None,
        tile: None,
    };
    order.insert(sort, placed);
    Ok(view)
}

pub(crate) fn block_changed(page: &PageId, block: &BlockId, created: Option<Created>) -> Written {
    Written {
        created,
        ..Written::block(page, block)
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn write_create_area(
        &mut self,
        name: &str,
        id: Option<&AreaId>,
    ) -> Result<Written, Error> {
        let id = self.fresh_id(id, Document::Area, AreaId::new)?;
        let doc = root_map::document(root_map::AREA, &self.device);
        let workspace = self.doc(&Document::Workspace)?;
        let map = model::top(workspace, AREAS)?;
        let fields = [(NAME, name)];
        model::insert_under(workspace, &map, id.as_str(), None, Place::Last, &fields)?;
        let mut written = Written::new(Document::Workspace, Changed::Areas);
        written.created = Some(Created::Area(id.clone()));
        written.hold(Document::Area(id), doc);
        Ok(written)
    }

    pub(crate) fn write_rename_area(
        &mut self,
        area: &AreaId,
        name: &str,
    ) -> Result<Written, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let entry = model::live(workspace, AREAS, area.as_str()).ok_or(Error::NotFound)?;
        workspace.put(&entry, NAME, name)?;
        Ok(Written::new(Document::Workspace, Changed::Areas))
    }

    pub(crate) fn write_create_page(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        title: &str,
        id: Option<&PageId>,
    ) -> Result<Written, Error> {
        let (id, doc, mut written) = self.new_page(area, parent, None, &[(TITLE, title)], id)?;
        written.new.push((Document::Page(id), doc));
        Ok(written)
    }

    pub(crate) fn new_page(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        after: Option<&PageId>,
        fields: &[(&str, &str)],
        id: Option<&PageId>,
    ) -> Result<(PageId, AutoCommit, Written), Error> {
        let id = self.fresh_id(id, Document::Page, PageId::new)?;
        let area_doc = self.doc(&Document::Area(area.clone()))?;
        let map = model::top(area_doc, PAGES)?;
        let parent = model::live_parent(area_doc, parent)?;
        let place = after.map_or(Place::Last, |after| Place::After(after.as_str()));
        model::insert_under(area_doc, &map, id.as_str(), parent, place, fields)?;
        self.empty_page(area, id)
    }

    pub(crate) fn new_last_page(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        title: &str,
        last: &mut model::LastKeys,
    ) -> Result<(PageId, AutoCommit, Written), Error> {
        let id = PageId::new()?;
        let area_doc = self.doc(&Document::Area(area.clone()))?;
        let map = model::top(area_doc, PAGES)?;
        let parent = model::live_parent(area_doc, parent)?;
        model::insert_last(area_doc, &map, id.as_str(), parent, last, &[(TITLE, title)])?;
        self.empty_page(area, id)
    }

    fn empty_page(
        &self,
        area: &AreaId,
        id: PageId,
    ) -> Result<(PageId, AutoCommit, Written), Error> {
        let doc = root_map::document(root_map::PAGE, &self.device);
        let mut written = Written::pages(area);
        written.touched.push(Document::Page(id.clone()));
        written.created = Some(Created::Page(id.clone()));
        Ok((id, doc, written))
    }

    pub(crate) fn write_rename_page(
        &mut self,
        page: &PageId,
        title: &str,
    ) -> Result<Written, Error> {
        let area = self.area_of(page)?;
        let mut written = self.write_page_field(page, TITLE, title)?;
        written.changed = vec![Changed::PageTitle(area, page.clone())];
        Ok(written)
    }

    pub(crate) fn write_page_field<'a>(
        &mut self,
        page: &PageId,
        field: &str,
        value: impl Into<Option<&'a str>>,
    ) -> Result<Written, Error> {
        let area = self.area_of(page)?;
        let area_doc = self.doc(&Document::Area(area.clone()))?;
        let entry = model::live(area_doc, PAGES, page.as_str()).ok_or(Error::NotFound)?;
        match value.into() {
            Some(value) => area_doc.put(&entry, field, value)?,
            None => area_doc.delete(&entry, field)?,
        }
        Ok(Written::new(
            Document::Area(area.clone()),
            Changed::Pages(area),
        ))
    }

    pub(crate) fn write_edit_text(
        &mut self,
        page: &PageId,
        block: &BlockId,
        at: usize,
        delete: usize,
        insert: &str,
    ) -> Result<Written, Error> {
        let doc = self.page_doc(page)?;
        let entry = model::of_kind(doc, block.as_str(), BlockKind::Code)
            .or_else(|| model::of_kind(doc, block.as_str(), BlockKind::Math))
            .ok_or(Error::NotFound)?;
        let content = model::child(doc, &entry, TEXT).ok_or(Error::NotFound)?;
        let end = at.checked_add(delete).ok_or(Error::OutOfRange)?;
        if !model::on_boundary(doc, &content, at) || !model::on_boundary(doc, &content, end) {
            return Err(Error::OutOfRange);
        }
        let delete = isize::try_from(delete).map_err(|_| Error::OutOfRange)?;
        doc.splice_text(&content, at, delete, insert)?;
        Ok(Written::block(page, block))
    }

    pub(crate) fn write_set_code_language(
        &mut self,
        page: &PageId,
        block: &BlockId,
        language: &str,
    ) -> Result<Written, Error> {
        let doc = self.page_doc(page)?;
        let entry = model::of_kind(doc, block.as_str(), BlockKind::Code).ok_or(Error::NotFound)?;
        if language.is_empty() {
            doc.delete(&entry, LANGUAGE)?;
        } else {
            doc.put(&entry, LANGUAGE, language)?;
        }
        Ok(Written::block(page, block))
    }

    pub(crate) fn add_block(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        kind: BlockKind,
        id: Option<&ViewId>,
        create: impl FnOnce(&mut AutoCommit, &BlockId) -> Result<(), Error>,
    ) -> Result<Written, Error> {
        let (doc, order) = self.page(page)?;
        let block = BlockId::new()?;
        create(doc, &block)?;
        let sort = order.key_after(after)?;
        let view = add_view(doc, order, sort, &block, kind, id)?;
        Ok(Written {
            created: Some(Created::Block { block, view }),
            ..Written::views(page)
        })
    }

    pub(crate) fn write_add_media_block(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        name: &str,
        media_type: &str,
        attachment: &AttachmentId,
        id: Option<&ViewId>,
    ) -> Result<Written, Error> {
        let size = self
            .store
            .attachment_size(attachment)?
            .ok_or(Error::NotFound)?;
        let file = Media {
            name: name.into(),
            media_type: media_type.into(),
            attachment: attachment.clone(),
            size,
        };
        self.add_block(page, after, BlockKind::Media, id, |doc, block| {
            let entry = model::insert(doc, BLOCKS, block.as_str(), &[(KIND, "media")])?;
            drawing::begin(doc, &entry)?;
            model::put_file(doc, &entry, &file)
        })
    }
}
