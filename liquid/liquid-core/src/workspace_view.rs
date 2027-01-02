use automerge::transaction::Transactable;
use automerge::{AutoCommit, ReadDoc};

use crate::connection;
use crate::database_query;
use crate::model::{
    self, APP, BLOCK, BLOCKS, GRID_COLUMNS, NAME, PAGE, SORT, TABLE, TILE, TITLE, VIEWS,
};
use crate::order::Order;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::{
    BlockId, BlockKind, Changed, Created, Document, Error, Layout, Mutation, Operation, PageId,
    Place, TabChange, TabId, TabSetup, TabTarget, Tile, View, ViewId, tab,
};

type Removed = (Vec<Document>, Vec<Changed>, Option<BlockId>);

fn table_of(order: &Order, view: &ViewId) -> Result<BlockId, Error> {
    let shown = order.view(view).ok_or(Error::NotFound)?;
    if shown.kind != BlockKind::Database {
        return Err(Error::WrongKind);
    }
    Ok(shown.block.clone())
}

impl<S: Store> Workspace<S> {
    pub(crate) fn write_add_table_view(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        table: &BlockId,
        title: &str,
        tabs: &[TabSetup],
    ) -> Result<Written, Error> {
        let template = self.template_of(page)?;
        self.stays_in_template(table, template.as_ref())?;
        let first = [TabSetup::of(Layout::Table)];
        let tabs = if tabs.is_empty() { &first[..] } else { tabs };
        let view = ViewId::new()?;
        let tabs: Vec<TabSetup> = {
            let database = self.tab_database(table)?;
            let tabs: Vec<TabSetup> = tabs
                .iter()
                .map(|setup| tab::live(&database, setup))
                .collect();
            for setup in &tabs {
                tab::check(&database, None, setup)?;
            }
            let doc = self.table_doc(table)?;
            model::insert(doc, VIEWS, view.as_str(), &[(PAGE, page.as_str())])?;
            tabs
        };
        let mut written = self.place_table_view(page, after, table, &view, title, &tabs)?;
        written.touched.push(Document::Table(table.clone()));
        written.changed.push(Changed::Table(table.clone()));
        Ok(written)
    }

    pub(crate) fn place_table_view(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        table: &BlockId,
        view: &ViewId,
        title: &str,
        tabs: &[TabSetup],
    ) -> Result<Written, Error> {
        let (doc, order) = self.page(page)?;
        let key = order.key_after(after)?;
        let entry = model::insert(
            doc,
            VIEWS,
            view.as_str(),
            &[(TABLE, table.as_str()), (TITLE, title), (SORT, &key)],
        )?;
        let first = tabs
            .first()
            .cloned()
            .unwrap_or_else(|| TabSetup::of(Layout::Table));
        tab::start(doc, &entry, view.as_str(), &first)?;
        let mut last = TabId::stored(view.as_str());
        for setup in tabs.iter().skip(1) {
            last = tab::add(doc, &entry, Place::After(&last), setup)?;
        }
        order.insert(
            key,
            View {
                id: view.clone(),
                block: table.clone(),
                title: title.to_string(),
                kind: BlockKind::Database,
                tabs: tab::read(doc, &entry, view.as_str()),
                joined: None,
                tile: None,
            },
        );
        let mut written = Written::views(page);
        written.created = Some(Created::Block {
            block: table.clone(),
            view: view.clone(),
        });
        Ok(written)
    }

    pub(crate) fn write_set_view_table(
        &mut self,
        page: &PageId,
        view: &ViewId,
        table: &BlockId,
    ) -> Result<Written, Error> {
        let (from, before) = {
            let order = self.page(page)?.1;
            let shown = order.view(view).ok_or(Error::NotFound)?;
            if shown.joined.is_some() {
                return Err(Error::WrongKind);
            }
            (table_of(order, view)?, shown.tabs.clone())
        };
        if &from == table {
            return Err(Error::NoChange);
        }
        let template = self.template_of(page)?;
        self.stays_in_template(table, template.as_ref())?;
        let setups: Vec<TabSetup> = {
            let database = self.tab_database(table)?;
            let setups: Vec<TabSetup> = before
                .iter()
                .map(|tab| tab::live(&database, &tab.setup))
                .collect();
            for setup in &setups {
                tab::check(&database, None, setup)?;
            }
            setups
        };
        let old = self.table_doc(&from)?;
        let shown = model::live(old, VIEWS, view.as_str()).ok_or(Error::NotFound)?;
        model::mark_deleted(old, &shown)?;
        model::insert(
            self.table_doc(table)?,
            VIEWS,
            view.as_str(),
            &[(PAGE, page.as_str())],
        )?;
        let mut written = self.write_tabs(page, view, |doc, entry| {
            doc.put(entry, TABLE, table.as_str())?;
            for (tab, setup) in before.iter().zip(&setups) {
                tab::set(doc, entry, &tab.id, &tab.setup, setup)?;
            }
            Ok(None)
        })?;
        self.page(page)?.1.set_block(view, table);
        written.touched.push(Document::Table(from.clone()));
        written.changed.push(Changed::Table(from));
        written.touched.push(Document::Table(table.clone()));
        written.changed.push(Changed::Table(table.clone()));
        Ok(written)
    }

    pub(crate) fn write_rename_view(
        &mut self,
        page: &PageId,
        view: &ViewId,
        title: &str,
    ) -> Result<Written, Error> {
        let (doc, order) = self.page(page)?;
        let entry = model::live(doc, VIEWS, view.as_str()).ok_or(Error::NotFound)?;
        let table = model::string(doc, &entry, TABLE)
            .filter(|_| order.view(view).is_some_and(|shown| shown.joined.is_none()))
            .map(|table| BlockId::stored(&table));
        let app = order
            .view(view)
            .filter(|shown| shown.kind == BlockKind::App)
            .map(|shown| shown.block.clone());
        let previous = model::string(doc, &entry, TITLE);
        doc.put(&entry, TITLE, title)?;
        order.set_title(view, title);
        let mut written = Written::views(page);
        if let Some(table) = table
            && let Some(name) = self.table_name(&table)?
            && (name.is_empty()
                || previous == Some(name) && self.last_named_from(view, page, &table)?)
        {
            let named = self.write_table_field(&table, NAME, title)?;
            written.touched.extend(named.touched);
            written.changed.extend(named.changed);
        }
        if let Some(app) = app {
            written.absorb(self.rename_app(&app, title)?);
        }
        Ok(written)
    }

    fn last_named_from(
        &mut self,
        view: &ViewId,
        page: &PageId,
        table: &BlockId,
    ) -> Result<bool, Error> {
        let documents = [Document::Page(page.clone()), Document::Table(table.clone())];
        let newest = self.store.history_of(&documents, None, 1)?;
        Ok(newest.iter().any(|action| {
            matches!(
                &action.operation,
                Operation::Mutation(Mutation::RenameView { view: named, .. }) if named == view
            ) && action
                .changes
                .iter()
                .any(|(document, _)| *document == Document::Workspace)
        }))
    }

    pub(crate) fn write_remove_views(
        &mut self,
        page: &PageId,
        first: &ViewId,
        last: &ViewId,
        actor: Option<&crate::Actor>,
    ) -> Result<Written, Error> {
        let views = self.views(page, 0, usize::MAX)?;
        let from = views
            .iter()
            .position(|view| &view.id == first)
            .ok_or(Error::NotFound)?;
        let to = views
            .iter()
            .position(|view| &view.id == last)
            .ok_or(Error::NotFound)?;
        if from > to {
            return Err(Error::OutOfRange);
        }
        let area = self.area_of(page)?;
        let run = &views[from..=to];
        let above = views[..from]
            .last()
            .filter(|_| run.iter().any(|view| view.kind != BlockKind::Section))
            .map(|view| view.id.clone());
        let mut written = Written::views(page);
        let mut apps = Vec::new();
        let permission = actor.map(|a| self.proposer_rights(a)).transpose()?;
        for view in run.iter().rev() {
            if view.kind == BlockKind::Database
                && view.joined.is_none()
                && self.table_name(&view.block)?.is_some()
                && let Some(by) = &permission
                && self
                    .permission_allows(by, &crate::role::Scope::Table(view.block.clone()))?
                    .apply
                && self.parent_in(&view.block, &area)?.as_ref() == Some(page)
                && self
                    .home_view(page, &view.block)?
                    .is_some_and(|home| home.id == view.id)
            {
                let own = self.own_tabs(&view.block)?;
                let pristine = matches!(own.as_slice(), [only]
                    if only.id.as_str() == view.block.as_str()
                        && only.setup == TabSetup::of(Layout::Table));
                let (doc, _) = self.page(page)?;
                if pristine
                    || model::children(doc, VIEWS).into_iter().any(|(id, entry)| {
                        model::deleted(doc, &entry)
                            && model::string(doc, &entry, TABLE).as_deref()
                                == Some(view.block.as_str())
                            && tab::read(doc, &entry, &id) == own
                    })
                {
                    let doc = self.table_doc(&view.block)?;
                    let entry = crate::database::entry(doc, &view.block)?;
                    tab::inherit(doc, &entry, &view.tabs)?;
                    written.touched.push(Document::Table(view.block.clone()));
                    written.changed.push(Changed::Table(view.block.clone()));
                }
            }
            let (touched, changed, app) = self.remove_view(page, &view.id)?;
            written.touched.extend(touched);
            written.changed.extend(changed);
            apps.extend(app);
        }
        let (doc, order) = self.page(page)?;
        written
            .changed
            .extend(join_at(doc, order, page, above.as_ref())?);
        for app in apps {
            written.absorb(self.delete_app_tables(&app)?);
        }
        Ok(written)
    }

    pub(crate) fn remove_view(&mut self, page: &PageId, view: &ViewId) -> Result<Removed, Error> {
        let (doc, order) = self.page(page)?;
        let entry = model::live(doc, VIEWS, view.as_str()).ok_or(Error::NotFound)?;
        if let Some(app) = model::string(doc, &entry, APP) {
            model::mark_deleted(doc, &entry)?;
            order.remove(view);
            let (mut touched, changed, last) =
                self.remove_app_view(page, view, &BlockId::stored(&app))?;
            touched.push(Document::Page(page.clone()));
            return Ok((touched, changed, last));
        }
        if let Some(table) = model::string(doc, &entry, TABLE) {
            model::mark_deleted(doc, &entry)?;
            order.remove(view);
            let table = BlockId::stored(&table);
            let table_doc = match self.table_doc(&table) {
                Ok(doc) => Some(doc),
                Err(Error::NotFound) => None,
                Err(error) => return Err(error),
            };
            if let Some(doc) = table_doc
                && let Some(shown) = model::live(doc, VIEWS, view.as_str())
            {
                model::mark_deleted(doc, &shown)?;
                return Ok((
                    vec![Document::Table(table.clone())],
                    vec![Changed::Table(table)],
                    None,
                ));
            }
            return Ok((Vec::new(), Vec::new(), None));
        }
        let block = BlockId::stored(&model::string(doc, &entry, BLOCK).ok_or(Error::NotFound)?);
        let last = !order.shows(&block, view);
        let connections = if last {
            connection::of_block(doc, page, &block)
        } else {
            Vec::new()
        };
        let app = last && model::of_kind(doc, block.as_str(), BlockKind::App).is_some();
        model::mark_deleted(doc, &entry)?;
        let mut changed = Vec::new();
        if last {
            if let Some(block_entry) = model::live(doc, BLOCKS, block.as_str()) {
                model::mark_deleted(doc, &block_entry)?;
            }
            changed.push(Changed::Block(page.clone(), block.clone()));
        }
        order.remove(view);
        let (touched, linked) = connection::disconnect(self, connections)?;
        changed.extend(linked);
        Ok((touched, changed, app.then_some(block)))
    }

    pub(crate) fn remove_app_view(
        &mut self,
        page: &PageId,
        view: &ViewId,
        app: &BlockId,
    ) -> Result<Removed, Error> {
        let shown = self.app_doc(app)?;
        if let Some(entry) = model::live(shown, VIEWS, view.as_str()) {
            model::mark_deleted(shown, &entry)?;
        }
        let mut touched = vec![Document::App(app.clone())];
        let mut changed = vec![Changed::App(app.clone())];
        let registry = self.leave_app(page, app)?;
        let last = registry.is_none().then(|| app.clone());
        if let Some(registry) = registry {
            touched.extend(registry.touched);
            changed.extend(registry.changed);
        }
        Ok((touched, changed, last))
    }

    pub(crate) fn leave_app(
        &mut self,
        page: &PageId,
        app: &BlockId,
    ) -> Result<Option<Written>, Error> {
        match self.app_views(app)?.first() {
            Some((_, next)) => self.repoint_app(app, page, next).map(Some),
            None => Ok(None),
        }
    }

    pub(crate) fn write_tile(
        &mut self,
        page: &PageId,
        view: &ViewId,
        tile: Option<Tile>,
    ) -> Result<Written, Error> {
        if tile.is_some_and(|tile| !tile.fits(GRID_COLUMNS)) {
            return Err(Error::OutOfRange);
        }
        let (doc, order) = self.page(page)?;
        order.view(view).ok_or(Error::NotFound)?;
        let entry = model::live(doc, VIEWS, view.as_str()).ok_or(Error::NotFound)?;
        match tile {
            Some(tile) => {
                let json = serde_json::to_string(&tile).map_err(|_| Error::WrongKind)?;
                doc.put(&entry, TILE, json)?;
            }
            None if doc.get(&entry, TILE)?.is_some() => doc.delete(&entry, TILE)?,
            None => {}
        }
        order.set_tile(view, tile);
        Ok(Written::views(page))
    }

    pub(crate) fn write_move_views(
        &mut self,
        page: &PageId,
        first: &ViewId,
        last: &ViewId,
        after: Option<&ViewId>,
    ) -> Result<Written, Error> {
        let (doc, order) = self.page(page)?;
        let run = order.run(first, last).ok_or(Error::OutOfRange)?;
        if order.above(first).map(|above| &above.id) == after {
            return Err(Error::NoChange);
        }
        if let Some(after) = after {
            order.view(after).ok_or(Error::NotFound)?;
            if run.iter().any(|view| &view.id == after) {
                return Err(Error::OutOfRange);
            }
        }
        for view in &run {
            order.lift(&view.id);
        }
        let mut previous = after.cloned();
        for view in run {
            let key = order.key_after(previous.as_ref())?;
            let entry = model::live(doc, VIEWS, view.id.as_str()).ok_or(Error::NotFound)?;
            doc.put(&entry, SORT, key.clone())?;
            previous = Some(view.id.clone());
            order.insert(key, view);
        }
        Ok(Written::views(page))
    }

    pub(crate) fn own_tabs(&mut self, block: &BlockId) -> Result<Vec<crate::Tab>, Error> {
        let doc = self.table_doc(block)?;
        let entry = crate::database::entry(doc, block)?;
        Ok(tab::read(doc, &entry, block.as_str()))
    }

    fn home_view(&mut self, page: &PageId, block: &BlockId) -> Result<Option<View>, Error> {
        let order = match self.page(page) {
            Ok((_, order)) => order,
            Err(Error::NotFound) => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(order
            .placed_views()
            .find(|view| {
                view.kind == BlockKind::Database && view.joined.is_none() && view.block == *block
            })
            .cloned())
    }

    pub fn table_view(
        &mut self,
        permission: &crate::Permission,
        block: &BlockId,
    ) -> Result<(Option<PageId>, View), Error> {
        use crate::role::Scope;
        if !self.reads_scope(permission, &Scope::Table(block.clone()))? {
            return Err(Error::NotFound);
        }
        let area = self.live_table_area(block)?;
        let tabs = match self.parent_in(block, &area)? {
            Some(page) if !self.reads_scope(permission, &Scope::Page(page.clone()))? => {
                vec![crate::Tab {
                    id: TabId::stored(block.as_str()),
                    setup: TabSetup::of(Layout::Table),
                }]
            }
            Some(page) => {
                if let Some(view) = self.home_view(&page, block)? {
                    return Ok((Some(page), view));
                }
                self.own_tabs(block)?
            }
            None => self.own_tabs(block)?,
        };
        Ok((
            None,
            View {
                id: ViewId::stored(block.as_str()),
                block: block.clone(),
                kind: BlockKind::Database,
                title: String::new(),
                tabs,
                tile: None,
                joined: None,
            },
        ))
    }

    pub(crate) fn tabs_database(&mut self, target: &TabTarget) -> Result<crate::Database, Error> {
        match target {
            TabTarget::View { page, view } => {
                let table = table_of(self.page(page)?.1, view)?;
                self.view_database(page, view, &table)
            }
            TabTarget::Table { block } => self.database(block)?.ok_or(Error::NotFound),
        }
    }

    pub(crate) fn edit_tabs(
        &mut self,
        target: &TabTarget,
        change: impl FnOnce(&mut AutoCommit, &automerge::ObjId) -> Result<Option<TabId>, Error>,
    ) -> Result<Written, Error> {
        match target {
            TabTarget::View { page, view } => self.write_tabs(page, view, change),
            TabTarget::Table { block } => {
                let doc = self.table_doc(block)?;
                let entry = crate::database::entry(doc, block)?;
                tab::keep(doc, &entry, block.as_str())?;
                let created = change(doc, &entry)?.map(Created::Tab);
                Ok(crate::workspace_table::table_changed(block, created))
            }
        }
    }

    pub(crate) fn write_add_tab(
        &mut self,
        target: &TabTarget,
        after: Option<&TabId>,
        setup: &TabSetup,
    ) -> Result<Written, Error> {
        let database = self.tabs_database(target)?;
        let setup = tab::live(&database, setup);
        tab::check(&database, None, &setup)?;
        if let TabTarget::View { page, view } = target {
            self.settle_joined(page, view)?;
        }
        self.edit_tabs(target, |doc, entry| {
            let place = after.map_or(Place::First, Place::After);
            tab::add(doc, entry, place, &setup).map(Some)
        })
    }

    pub(crate) fn write_set_tab(
        &mut self,
        target: &TabTarget,
        tab: &TabId,
        change: &TabChange,
    ) -> Result<Written, Error> {
        let database = self.tabs_database(target)?;
        let tabs = match target {
            TabTarget::View { page, view } => self.view(page, view)?.ok_or(Error::NotFound)?.tabs,
            TabTarget::Table { block } => self.own_tabs(block)?,
        };
        let before = tabs
            .into_iter()
            .find(|shown| &shown.id == tab)
            .ok_or(Error::NotFound)?
            .setup;
        let mut change = change.clone();
        if let Some(filters) = &mut change.filters {
            database_query::numbered(&database, filters)?;
        }
        let mut after = before.clone();
        change.onto(&mut after);
        tab::check(&database, Some(&before), &after)?;
        if let TabTarget::View { page, view } = target {
            self.settle_joined(page, view)?;
        }
        self.edit_tabs(target, |doc, entry| {
            tab::set(doc, entry, tab, &before, &after).map(|()| None)
        })
    }

    pub(crate) fn write_tabs(
        &mut self,
        page: &PageId,
        view: &ViewId,
        change: impl FnOnce(&mut AutoCommit, &automerge::ObjId) -> Result<Option<TabId>, Error>,
    ) -> Result<Written, Error> {
        let (doc, order) = self.page(page)?;
        table_of(order, view)?;
        let entry = model::live(doc, VIEWS, view.as_str()).ok_or(Error::NotFound)?;
        tab::keep(doc, &entry, view.as_str())?;
        let created = change(doc, &entry)?;
        order.set_tabs(view, tab::read(doc, &entry, view.as_str()));
        let mut written = Written::views(page);
        written.created = created.map(Created::Tab);
        Ok(written)
    }
}

pub(crate) fn join_at(
    doc: &mut AutoCommit,
    order: &mut Order,
    page: &PageId,
    above: Option<&ViewId>,
) -> Result<Vec<Changed>, Error> {
    let Some((upper, lower)) =
        above.and_then(|above| crate::workspace_section::joinable(order, above))
    else {
        return Ok(Vec::new());
    };
    crate::workspace_section::join(doc, order, &upper, &lower)?;
    Ok(vec![
        Changed::Block(page.clone(), upper.block),
        Changed::Block(page.clone(), lower.block),
    ])
}
