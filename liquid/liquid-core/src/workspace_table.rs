use std::collections::{BTreeSet, HashMap};

use automerge::AutoCommit;
use automerge::transaction::Transactable;

use crate::app::OWNING_APP;
use crate::database::Rest;
use crate::model::{self, AREA, ICON, NAME, PAGE, SORT, Siblings, TABLES, TEMPLATE, VIEWS};
use crate::root_map;
use crate::store::Store;
use crate::template::TablePart;
use crate::workspace::{Workspace, Written};
use crate::workspace_index::removed;
use crate::workspace_page::fresh_view;
use crate::{
    Actor, Applied, AreaId, BlockId, BlockKind, Cell, Changed, ChartSource, Created, Document,
    Error, FieldId, FieldKind, Formula, Found, Layout, Media, Mutation, Origin, PageId, Permission,
    Place, Request, RowId, TabSetup, Target, ValueChange, ViewId, calculation, chart, connection,
    database, link_index, numbering, tab, values,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dependent {
    Table(BlockId, String),
    Link(String),
    Formula(String),
    App(String),
    Chart(String),
    Calculation(String),
    View(String),
    OwnAutomation(String),
    WorkspaceAutomation(String),
    Unreadable,
}

pub(crate) fn table_changed(table: &BlockId, created: Option<Created>) -> Written {
    let mut written = Written::new(
        Document::Table(table.clone()),
        Changed::Table(table.clone()),
    );
    written.created = created;
    written
}

pub struct TableLoss {
    pub id: BlockId,
    pub name: String,
    pub rows: usize,
    pub written: usize,
    pub shown: Vec<String>,
    pub dependents: Vec<Dependent>,
}

impl<S: Store> Workspace<S> {
    pub fn deletion(
        &mut self,
        mutation: &Mutation,
    ) -> Result<(Vec<PageId>, Vec<TableLoss>), Error> {
        let mut taken = self.tables_taken(mutation)?;
        let branch = match mutation {
            Mutation::DeletePage { page } => {
                let area = self.area_of(page)?;
                self.branch(&area, page)?
            }
            Mutation::DeleteTable { block } => {
                taken.insert(block.clone());
                Vec::new()
            }
            _ => return Err(Error::NotAllowed),
        };
        let mut gone = branch.clone();
        let mut losses = Vec::new();
        for id in &taken {
            gone.extend(self.written_row_pages(id)?);
        }
        for table in self
            .every_table()?
            .into_iter()
            .filter(|t| taken.contains(&t.id))
        {
            let home = self.table_parent(&table)?;
            let id = table.id;
            let mut shown = Vec::new();
            for (page, _) in self.table_views(&id)? {
                if gone.contains(&page)
                    || home.as_ref() == Some(&page)
                    || !self.page_lives(&page)?
                {
                    continue;
                }
                let name = match self.row_page_title(&page)? {
                    Some(title) => title,
                    None => {
                        let area = self.area_of(&page)?;
                        self.page_entry(&area, &page)?.ok_or(Error::NotFound)?.title
                    }
                };
                if !shown.contains(&name) {
                    shown.push(name);
                }
            }
            let dependents = self.scanning(|w| w.dependents_of(&id, &gone, &taken))?;
            let index = self.table_index(&id)?.1;
            losses.push(TableLoss {
                rows: index.rows.len(),
                written: index.written_rows().count(),
                id,
                name: table.name,
                shown,
                dependents,
            });
        }
        Ok((branch, losses))
    }

    pub fn table_dependents(&mut self, table: &BlockId) -> Result<Vec<Dependent>, Error> {
        self.scanning(|w| w.dependents_of(table, &[], &BTreeSet::new()))
    }

    pub(crate) fn pages_with_rows(
        &mut self,
        mut include: impl FnMut(&mut Self, &BlockId) -> Result<bool, Error>,
    ) -> Result<Vec<PageId>, Error> {
        let mut pages = Vec::new();
        for area in self.all_areas()? {
            pages.extend(self.pages(&area.id)?.into_iter().map(|page| page.id));
        }
        for table in self.every_table()? {
            self.visiting(Document::Table(table.id.clone()), |w| {
                if include(w, &table.id)? {
                    pages.extend(w.written_row_pages(&table.id)?);
                }
                Ok::<_, Error>(())
            })?;
        }
        Ok(pages)
    }

    fn dependents_of(
        &mut self,
        table: &BlockId,
        gone: &[PageId],
        taken: &BTreeSet<BlockId>,
    ) -> Result<Vec<Dependent>, Error> {
        if self.table_name(table)?.is_none() {
            self.require_trashed_table(table)?;
        }
        let mut found = Vec::new();
        for app in self.apps()? {
            let connected = self.visiting(Document::App(app.id.clone()), |w| {
                let doc = w.app_doc(&app.id)?;
                Ok::<_, Error>(
                    crate::app::read_connections(doc, &automerge::ROOT)
                        .values()
                        .any(|id| id == table),
                )
            });
            match connected {
                Ok(true)
                    if !gone.contains(&app.page)
                        || self
                            .app_views(&app.id)?
                            .iter()
                            .any(|(_, page)| !gone.contains(page)) =>
                {
                    found.push(Dependent::App(app.name))
                }
                Err(Error::Document(_) | Error::NotFound) => {
                    if !found.contains(&Dependent::Unreadable) {
                        found.push(Dependent::Unreadable);
                    }
                }
                Err(error) => return Err(error),
                Ok(_) => {}
            }
        }
        for reader in self.link_dependents(table)? {
            if reader != *table && !taken.contains(&reader) {
                found.extend(self.table_name(&reader)?.map(Dependent::Link));
            }
        }
        let pages = self.pages_with_rows(|w, shown| {
            if shown == table || taken.contains(shown) {
                return Ok(false);
            }
            for field in w.table_fields(shown)? {
                if field.kind == FieldKind::Formula && reads(&field.formula, table) {
                    found.push(Dependent::Formula(field.name));
                }
            }
            Ok(true)
        })?;
        for page in pages {
            if gone.contains(&page) {
                continue;
            }
            let document = Document::Page(page.clone());
            match self.visiting(document, |w| w.dependents_on(&page, table)) {
                Err(Error::Document(_)) if taken.contains(table) => {
                    if !found.contains(&Dependent::Unreadable) {
                        found.push(Dependent::Unreadable);
                    }
                }
                uses => found.extend(uses?),
            }
        }
        for automation in self.automations()? {
            if !automation.setup.tables().any(|used| used == table) {
                continue;
            }
            let name = automation.setup.name;
            found.push(if automation.owner.as_ref() == Some(table) {
                Dependent::OwnAutomation(name)
            } else {
                Dependent::WorkspaceAutomation(name)
            });
        }
        Ok(found)
    }

    fn dependents_on(&mut self, page: &PageId, table: &BlockId) -> Result<Vec<Dependent>, Error> {
        let mut found = Vec::new();
        for view in self.views(page, 0, usize::MAX)? {
            let doc = self.page_doc(page)?;
            match view.kind {
                BlockKind::Chart
                    if matches!(
                        chart::stored(doc, &view.block).and_then(|setup| setup.source),
                        Some(ChartSource::Table(ref source)) if source == table
                    ) =>
                {
                    found.push(Dependent::Chart(view.title));
                }
                BlockKind::Calculation
                    if calculation::formulas(doc, &view.block)
                        .iter()
                        .any(|formula| reads(formula, table)) =>
                {
                    found.push(Dependent::Calculation(view.title));
                }
                BlockKind::Database if view.joined.is_some() && view.tables().contains(table) => {
                    found.push(Dependent::View(view.title));
                }
                _ => {}
            }
        }
        Ok(found)
    }

    pub(crate) fn write_add_database_block(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        name: &str,
        layout: Layout,
        id: Option<&ViewId>,
    ) -> Result<Written, Error> {
        let area = self.area_of(page)?;
        let template = self.template_of(page)?;
        let part = self.empty_table(name, None)?;
        let (table, mut written) =
            self.write_new_table(&area, part, template.as_ref(), Some(page))?;
        let (_, doc) = written.new.last_mut().expect("the new Table");
        let mut setup = TabSetup::of(layout);
        match layout {
            Layout::Table => {}
            Layout::List => {
                database::add_field(doc, &table, Place::Last, "Done", FieldKind::Checkbox)?;
            }
            Layout::Board => {
                let status =
                    database::add_field(doc, &table, Place::Last, "Status", FieldKind::Select)?;
                for (color, option) in ["Not started", "In progress", "Done"].iter().enumerate() {
                    database::add_option(doc, &table, &status, option, color as u8)?;
                }
                setup.group = Some(status);
            }
            Layout::Calendar => {
                let date = database::add_field(doc, &table, Place::Last, "Date", FieldKind::Date)?;
                setup.date = Some(date);
            }
        }
        self.show_new_table(written, page, after, &table, name, &[setup], id)
    }

    pub(crate) fn write_filled_table(
        &mut self,
        (page, after): (&PageId, Option<&ViewId>),
        name: &str,
        table: &BlockId,
        id: Option<&ViewId>,
    ) -> Result<Written, Error> {
        self.write_named_table((page, after), (name, name), table, id)
    }

    pub(crate) fn write_named_table(
        &mut self,
        (page, after): (&PageId, Option<&ViewId>),
        (name, title): (&str, &str),
        table: &BlockId,
        id: Option<&ViewId>,
    ) -> Result<Written, Error> {
        let area = self.area_of(page)?;
        let template = self.template_of(page)?;
        let part = self.empty_table(name, Some(table))?;
        let (table, written) = self.write_new_table(&area, part, template.as_ref(), Some(page))?;
        let tab = TabSetup::of(Layout::Table);
        self.show_new_table(written, page, after, &table, title, &[tab], id)
    }

    pub(crate) fn write_first_table(
        &mut self,
        mut written: Written,
        view: &ViewId,
    ) -> Result<Written, Error> {
        let Some(Created::Page(page)) = written.created.clone() else {
            return Err(Error::NotFound);
        };
        self.hold_new(&mut written);
        written.absorb(self.write_add_database_block(
            &page,
            None,
            "",
            Layout::Table,
            Some(view),
        )?);
        Ok(written)
    }

    pub(crate) fn write_duplicate_table(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        source: &BlockId,
        name: &str,
        tabs: &[TabSetup],
        id: Option<&ViewId>,
    ) -> Result<Written, Error> {
        let (mut part, outside) = self.read_table(source, name)?;
        let database = self.tab_database(source)?;
        let tabs: Vec<TabSetup> = tabs
            .iter()
            .map(|setup| tab::live(&database, setup))
            .collect();
        for setup in &tabs {
            tab::check(&database, None, setup)?;
        }
        let area = self.area_of(page)?;
        let template = self.template_of(page)?;
        self.all_stay_in_template(&outside, template.as_ref())?;
        let pages = std::mem::take(&mut part.pages);
        let (table, written) = self.write_new_table(&area, part, template.as_ref(), Some(page))?;
        let mut written = self.show_new_table(written, page, after, &table, name, &tabs, id)?;
        self.hold_new(&mut written);
        let placed = self.place_row_pages(&table, pages, &mut written)?;
        self.show_placed(&placed, &mut written)?;
        Ok(written)
    }

    #[allow(clippy::too_many_arguments)]
    fn show_new_table(
        &mut self,
        mut written: Written,
        page: &PageId,
        after: Option<&ViewId>,
        table: &BlockId,
        title: &str,
        tabs: &[TabSetup],
        id: Option<&ViewId>,
    ) -> Result<Written, Error> {
        let view = fresh_view(self.page(page)?.1, id)?;
        let (_, doc) = written.new.last_mut().expect("the new Table");
        model::insert(doc, VIEWS, view.as_str(), &[(PAGE, page.as_str())])?;
        let shown = self.place_table_view(page, after, table, &view, title, tabs)?;
        written.touched.extend(shown.touched);
        written.changed.extend(shown.changed);
        written.created = shown.created;
        Ok(written)
    }

    pub(crate) fn empty_table(
        &mut self,
        name: &str,
        id: Option<&BlockId>,
    ) -> Result<TablePart, Error> {
        let id = self.fresh_id(id, Document::Table, BlockId::new)?;
        let mut doc = root_map::document(root_map::TABLE, &self.device);
        database::create(&mut doc, &id)?;
        Ok(TablePart {
            id,
            name: name.to_owned(),
            icon: String::new(),
            app: None,
            template: None,
            doc,
            pages: Vec::new(),
        })
    }

    pub(crate) fn write_create_table(
        &mut self,
        area: &AreaId,
        name: &str,
        id: Option<&BlockId>,
    ) -> Result<(BlockId, Written), Error> {
        let part = self.empty_table(name, id)?;
        self.write_new_table(area, part, None, None)
    }

    pub(crate) fn write_new_table(
        &mut self,
        area: &AreaId,
        part: TablePart,
        template: Option<&PageId>,
        parent: Option<&PageId>,
    ) -> Result<(BlockId, Written), Error> {
        let area_doc = self.doc(&Document::Area(area.clone()))?;
        let mut written = Written::new(Document::Workspace, Changed::Tables);
        if part.app.is_none() {
            let map = model::top(area_doc, model::PLACES)?;
            model::insert_under(
                area_doc,
                &map,
                part.id.as_str(),
                parent.map(PageId::as_str),
                Place::Last,
                &[],
            )?;
            written.absorb(Written::pages(area));
        } else {
            written.changed.push(Changed::Pages(area.clone()));
        }
        let TablePart {
            id: table,
            name,
            icon,
            app,
            template: _,
            mut doc,
            pages: _,
        } = part;
        let workspace = self.doc(&Document::Workspace)?;
        let sort = Siblings::of(workspace, TABLES).key(Place::Last)?;
        let mut fields = vec![
            (NAME, name.as_str()),
            (AREA, area.as_str()),
            (SORT, sort.as_str()),
        ];
        if !icon.is_empty() {
            fields.push((ICON, &icon));
        }
        if let Some(app) = &app {
            fields.push((OWNING_APP, app.as_str()));
        }
        if let Some(template) = template {
            fields.push((TEMPLATE, template.as_str()));
        }
        model::insert(workspace, TABLES, table.as_str(), &fields)?;
        if template.is_none() {
            numbering::claim_copied(workspace, &table, &mut doc)?;
        }
        let (touched, changed) = self.link_table(&table, &doc)?;
        written.touched.push(Document::Table(table.clone()));
        written.touched.extend(touched);
        written.changed.push(Changed::Table(table.clone()));
        written.changed.extend(changed);
        written.new.push((Document::Table(table.clone()), doc));
        Ok((table, written))
    }

    fn link_table(
        &mut self,
        table: &BlockId,
        doc: &AutoCommit,
    ) -> Result<(Vec<Document>, Vec<Changed>), Error> {
        let fields = database::read(doc, table)?.map_or_else(Vec::new, |read| read.fields);
        let (touched, changed) = connection::connect(self, connection::of_table(table, &fields))?;
        let targets: Vec<BlockId> = fields
            .iter()
            .filter_map(|field| field.link.clone())
            .collect();
        link_index::relink(self.doc(&Document::Workspace)?, table, &targets)?;
        Ok((touched, changed))
    }

    pub(crate) fn write_table_field(
        &mut self,
        table: &BlockId,
        field: &str,
        value: &str,
    ) -> Result<Written, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let entry = model::live(workspace, TABLES, table.as_str()).ok_or(Error::NotFound)?;
        workspace.put(&entry, field, value)?;
        let mut written = Written::new(Document::Workspace, Changed::Tables);
        written.changed.push(Changed::Table(table.clone()));
        Ok(written)
    }

    pub(crate) fn write_delete_table(&mut self, table: &BlockId) -> Result<Written, Error> {
        self.remove_table(table, true)
    }

    pub(crate) fn remove_table(
        &mut self,
        table: &BlockId,
        keep_other_views: bool,
    ) -> Result<Written, Error> {
        let area = self.live_table_area(table)?;
        let doc = self.doc(&Document::Area(area.clone()))?;
        let home = model::live(doc, model::PLACES, table.as_str())
            .and_then(|entry| model::string(doc, &entry, model::PARENT));
        let shown = self.table_views(table)?;
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let rows = self.removed_rows(table)?;
        let index = self.table_index(table)?.1;
        let pages: Vec<PageId> = index.pages(table).collect();
        let own: Vec<PageId> = index.written_pages(table).collect();
        let mut over = self.joined_views(table)?;
        over.extend(shown.iter().cloned());
        over.sort_unstable();
        over.dedup();
        let mut left = Written::default();
        for (page, view) in over {
            if own.contains(&page) {
                continue;
            }
            let held = match self.view(&page, &view) {
                Err(Error::NotFound | Error::Document(_)) => None,
                held => held?,
            };
            if held.is_some_and(|held| {
                held.joins(table) || held.joined.is_some() && held.block == *table
            }) && self.page_lives(&page)?
            {
                left.absorb(self.write_leave_view(&page, &view, table)?);
            }
        }
        let workspace = self.doc(&Document::Workspace)?;
        let entry = model::live(workspace, TABLES, table.as_str()).ok_or(Error::NotFound)?;
        model::mark_deleted(workspace, &entry)?;
        link_index::relink(workspace, table, &[])?;
        let mut written = Written::new(Document::Workspace, Changed::Tables);
        written.changed.push(Changed::Table(table.clone()));
        written.absorb(left);
        let doc = self.doc(&Document::Area(area.clone()))?;
        if let Some(entry) = model::live(doc, model::PLACES, table.as_str()) {
            model::mark_deleted(doc, &entry)?;
            written.absorb(Written::pages(&area));
        }
        written.index.push(removed(Found::Table, table.as_str()));
        written.index.extend(rows);
        for page in &pages {
            written.index.extend(self.uncommented(page)?);
        }
        self.delete_under(&area, &pages, &mut written)?;
        self.table_deleted(table, &database, &mut written)?;
        self.grants_left(&[Target::Table(table.clone())], &mut written)?;
        let (touched, changed) =
            connection::disconnect(self, connection::of_table(table, &database.fields))?;
        written.changed.extend(changed);
        for page in &own {
            self.leave_row_page(page, &mut written)?;
        }
        written = written.also(touched);
        for (page, view) in shown {
            if keep_other_views && home.as_deref() != Some(page.as_str())
                || own.contains(&page)
                || !self.page_lives(&page)?
            {
                continue;
            }
            let (doc, order) = match self.page(&page) {
                Ok(loaded) => loaded,
                Err(Error::NotFound) => continue,
                Err(error) => return Err(error),
            };
            if order.view(&view).is_some_and(|shown| shown.block != *table) {
                continue;
            }
            if let Some(entry) = model::live(doc, VIEWS, view.as_str()) {
                let above = order.above(&view).map(|above| above.id.clone());
                model::mark_deleted(doc, &entry)?;
                order.remove(&view);
                let joined = crate::workspace_view::join_at(doc, order, &page, above.as_ref())?;
                written.changed.extend(joined);
                written.touched.push(Document::Page(page.clone()));
                written.changed.push(Changed::Views(page));
            }
        }
        Ok(written)
    }

    pub fn link_row(
        &mut self,
        actor: Actor,
        origin: Origin,
        (block, row, field): (BlockId, RowId, FieldId),
        link: &RowId,
        on: bool,
    ) -> Result<Applied, Error> {
        let link = Cell::Links(vec![link.clone()]);
        let (add, remove) = if on {
            (link, Cell::Empty)
        } else {
            (Cell::Empty, link)
        };
        self.apply(Request {
            actor,
            origin,
            mutation: Mutation::ChangeValues {
                block,
                row,
                cells: Vec::new(),
                values: vec![ValueChange { field, add, remove }],
            },
        })
    }

    pub fn change_files(
        &mut self,
        actor: Actor,
        origin: Origin,
        (block, row, field): (BlockId, RowId, FieldId),
        add: Vec<Media>,
        remove: Option<(&Media, usize)>,
    ) -> Result<Applied, Error> {
        if self.authority(&actor)? != Permission::Owner {
            return Err(Error::NotAllowed);
        }
        let (_, index) = self.table_index(&block)?;
        let cells = index.cells(&row).ok_or(Error::NotFound)?;
        let mut files = match cells.get(field.as_str()) {
            Some(Cell::Files(files)) => files.clone(),
            None | Some(Cell::Empty) => Vec::new(),
            Some(_) => return Err(Error::WrongKind),
        };
        if let Some((gone, equal_before)) = remove {
            let same = |file: &Media| file.attachment == gone.attachment && file.name == gone.name;
            let mut equal = (0..files.len()).filter(|at| same(&files[*at]));
            match equal.nth(equal_before) {
                Some(at) => drop(files.remove(at)),
                None if add.is_empty() => return Err(Error::NoChange),
                None => {}
            }
        }
        files.extend(add);
        let value = if files.is_empty() {
            Cell::Empty
        } else {
            Cell::Files(files)
        };
        self.apply(Request {
            actor,
            origin,
            mutation: Mutation::SetCell {
                block,
                row,
                field,
                value,
            },
        })
    }

    fn held_of(
        &mut self,
        block: &BlockId,
        row: &RowId,
        change: &ValueChange,
    ) -> Result<Cell, Error> {
        let (doc, index) = self.table_index(block)?;
        let (kind, several) = database::holds(doc, block, &change.field)?;
        let cells = index.cells(row).ok_or(Error::NotFound)?;
        let held = cells.get(change.field.as_str()).map(values::ids);
        let held = held.filter(|_| several).unwrap_or_default();
        let mut again = values::ids(&change.add);
        again.retain(|id| held.contains(id));
        Ok(values::holding(kind, several, &again))
    }

    pub(crate) fn write_change_values(
        &mut self,
        block: &BlockId,
        row: &RowId,
        change: &ValueChange,
        by_person: bool,
    ) -> Result<bool, Error> {
        let field = &change.field;
        let again = self.held_of(block, row, change)?;
        let mut add = change.add.clone();
        if let Cell::Links(rows) = &mut add
            && let Some(target) = self.link_target(block, field)?
        {
            self.name_as_linked(&target, rows)?;
        }
        let (doc, index) = self.table_index(block)?;
        let holds = database::holds(doc, block, field)?;
        let same_kind = |cell: &Cell| {
            matches!(
                (holds.0, cell),
                (_, Cell::Empty)
                    | (FieldKind::Select, Cell::Select(_) | Cell::Options(_))
                    | (FieldKind::Link, Cell::Links(_))
            )
        };
        if !matches!(holds.0, FieldKind::Select | FieldKind::Link)
            || !same_kind(&add)
            || !same_kind(&change.remove)
        {
            return Err(Error::WrongKind);
        }
        let now = index.cells(row).ok_or(Error::NotFound)?.get(field.as_str());
        let mut value = values::changed(holds, now, &add, &change.remove);
        self.drop_gone_links(block, field, &mut value, &add)?;
        let seen = values::ids(&change.remove);
        let changed = self.write_seen(block, row, field, (&value, by_person), &seen)?;
        if again != Cell::Empty {
            let (doc, index) = self.table_index(block)?;
            database::add_again(doc, index, block, row, field, &again)?;
        }
        Ok(changed)
    }

    pub(crate) fn drop_gone_links(
        &mut self,
        block: &BlockId,
        field: &FieldId,
        value: &mut Cell,
        added: &Cell,
    ) -> Result<(), Error> {
        let Cell::Links(linked) = value else {
            return Ok(());
        };
        let target = self.link_target(block, field)?.ok_or(Error::WrongKind)?;
        let doc = self.table_doc(&target)?;
        let added = values::ids(added);
        linked.retain(|known| {
            added.contains(&known.as_str()) || database::linkable(doc, &target, known).is_ok()
        });
        if linked.is_empty() {
            *value = Cell::Empty;
        }
        Ok(())
    }

    pub(crate) fn write_drag(
        &mut self,
        block: &BlockId,
        row: &RowId,
        field: &FieldId,
        from: Option<&Cell>,
        (to, by_person): (&Cell, bool),
    ) -> Result<Written, Error> {
        let (doc, index) = self.table_index(block)?;
        let holds = database::holds(doc, block, field)?;
        let Some(from) = from.filter(|_| holds.1) else {
            return self.write_set_cell(block, row, field, to, by_person);
        };
        let now = index.cells(row).ok_or(Error::NotFound)?.get(field.as_str());
        let mut left = values::changed(holds, now, to, from);
        self.drop_gone_links(block, field, &mut left, to)?;
        if *to == Cell::Empty && left != Cell::Empty {
            return Err(Error::Refused("The row has other values.".into()));
        }
        self.write_set_cell(block, row, field, &left, by_person)
    }

    pub fn surplus(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        start: usize,
        limit: usize,
    ) -> Result<database::Surplus, Error> {
        self.holding(table, field, 2, (start, limit))
    }

    pub(crate) fn holding(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        least: usize,
        window: (usize, usize),
    ) -> Result<database::Surplus, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let known = self.live_links(table, database.field(field)?)?;
        let live = |id: &str| known.as_ref().is_none_or(|known| known.contains(id));
        let (_, index) = self.table_index(table)?;
        let mut found = database::surplus(index, &database, field, &live, least, window)?;
        self.finish_rows(&Permission::Owner, table, &mut found.shown)?;
        Ok(found)
    }

    pub(crate) fn write_set_several(
        &mut self,
        block: &BlockId,
        field: &FieldId,
        several: bool,
        rest: Option<&str>,
    ) -> Result<Written, Error> {
        let mut names: HashMap<String, String> = HashMap::new();
        let database = self.database(block)?.ok_or(Error::NotFound)?;
        let known = database.field(field)?;
        let linked = if several {
            None
        } else {
            self.live_links(block, known)?
        };
        let live = |id: &str| linked.as_ref().is_none_or(|linked| linked.contains(id));
        if !several && rest.is_some() {
            let options = known.options.iter();
            let named = |name: &str| crate::loss::shown(name).to_owned();
            names.extend(options.map(|option| (option.id.to_string(), named(&option.name))));
            if known.kind == FieldKind::Link {
                for row in self.surplus(block, field, 0, usize::MAX)?.shown {
                    let linked = row.links.into_iter().filter(|(id, _)| id == field);
                    names.extend(
                        linked
                            .flat_map(|(_, rows)| rows)
                            .map(|linked| (linked.id.to_string(), named(&linked.name))),
                    );
                }
            }
        }
        let (doc, index) = self.table_index(block)?;
        let rest = match rest.filter(|_| !several) {
            Some(name) => {
                let place = Place::After(field);
                Some(database::add_field(
                    doc,
                    block,
                    place,
                    name,
                    FieldKind::Text,
                )?)
            }
            None => None,
        };
        let left = Rest {
            field: rest.as_ref(),
            names: &names,
        };
        database::set_several(doc, index, block, field, several, &live, &left)?;
        Ok(table_changed(block, rest.map(Created::Field)))
    }

    pub(crate) fn write_row(
        &mut self,
        block: &BlockId,
        place: Place<&RowId>,
        (cells, by_person): (&[(FieldId, Cell)], bool),
    ) -> Result<RowId, Error> {
        let (doc, index) = self.table_index(block)?;
        let row = database::add_row(doc, index, block, place)?;
        self.write_cells(block, &row, (cells, by_person))?;
        Ok(row)
    }

    pub(crate) fn write_cells(
        &mut self,
        block: &BlockId,
        row: &RowId,
        (cells, by_person): (&[(FieldId, Cell)], bool),
    ) -> Result<(), Error> {
        for (field, value) in cells {
            self.write_set_cell(block, row, field, value, by_person)?;
        }
        Ok(())
    }

    pub(crate) fn write_remove_rows(
        &mut self,
        block: &BlockId,
        rows: &[RowId],
    ) -> Result<Written, Error> {
        let mut written = table_changed(block, None);
        let area = self.live_table_area(block)?;
        let mut pages = Vec::new();
        for row in rows {
            let page = self.row_page(block, row)?;
            pages.push(page);
        }
        let (doc, index) = self.table_index(block)?;
        database::remove_rows(doc, index, block, rows)?;
        for page in &pages {
            self.leave_row_page(page, &mut written)?;
            written.index.extend(self.uncommented(page)?);
        }
        self.delete_under(&area, &pages, &mut written)?;
        if self.table_name(block)?.is_none() {
            return Err(Error::Nested);
        }
        Ok(written)
    }

    pub(crate) fn write_set_cell(
        &mut self,
        block: &BlockId,
        row: &RowId,
        field: &FieldId,
        value: &Cell,
        by_person: bool,
    ) -> Result<Written, Error> {
        if self.write_seen(block, row, field, (value, by_person), &[])? {
            Ok(table_changed(block, None))
        } else {
            Ok(Written::default())
        }
    }

    fn write_seen(
        &mut self,
        block: &BlockId,
        row: &RowId,
        field: &FieldId,
        (value, by_person): (&Cell, bool),
        seen: &[&str],
    ) -> Result<bool, Error> {
        let value = self.held_cell(block, field, value)?;
        let (_, index) = self.table_index(block)?;
        let now = index.cells(row).ok_or(Error::NotFound)?.get(field.as_str());
        let mut gone: Vec<String> = Vec::new();
        if let Some(Cell::Links(linked)) = now.cloned()
            && let Some(target) = self.link_target(block, field)?
        {
            let doc = match self.table_doc(&target) {
                Ok(doc) => Some(&*doc),
                Err(Error::NotFound) => None,
                Err(error) => return Err(error),
            };
            for id in linked.iter().filter(|id| !seen.contains(&id.as_str())) {
                if doc.is_none_or(|doc| database::linkable(doc, &target, id).is_err()) {
                    gone.push(id.to_string());
                }
            }
        }
        let (doc, index) = self.table_index(block)?;
        let written = (by_person, gone.as_slice());
        let before = doc.pending_ops();
        database::set_cell(doc, index, block, row, field, &value, written)?;
        Ok(doc.pending_ops() > before)
    }

    pub(crate) fn held_cell(
        &mut self,
        block: &BlockId,
        field: &FieldId,
        value: &Cell,
    ) -> Result<Cell, Error> {
        match value {
            Cell::Files(files) => {
                let mut checked = Vec::with_capacity(files.len().min(crate::MAX_FILES + 1));
                for file in files.iter().take(crate::MAX_FILES + 1) {
                    let size = self
                        .store
                        .attachment_size(&file.attachment)?
                        .ok_or(Error::NotFound)?;
                    checked.push(Media {
                        size,
                        ..file.clone()
                    });
                }
                return Ok(Cell::Files(checked));
            }
            Cell::Links(rows) => {
                let target = self.link_target(block, field)?.ok_or(Error::WrongKind)?;
                let doc = self.table_doc(&target)?;
                for linked in rows {
                    database::linkable(doc, &target, linked)?;
                }
            }
            _ => {}
        }
        Ok(value.clone())
    }

    fn link_target(&mut self, block: &BlockId, field: &FieldId) -> Result<Option<BlockId>, Error> {
        database::link_target(self.table_doc(block)?, block, field)
    }

    pub(crate) fn write_set_field_link(
        &mut self,
        block: &BlockId,
        field: &FieldId,
        table: Option<&BlockId>,
    ) -> Result<Written, Error> {
        if let Some(target) = table {
            self.table_doc(target)?;
            let template = self.table_template(block)?;
            self.stays_in_template(target, template.as_ref())?;
        }
        database::set_link(self.table_doc(block)?, block, field, table)?;
        self.relink_table(block)?;
        let mut written = table_changed(block, None);
        self.field_retyped(block, field, &mut written)?;
        Ok(written.also(vec![Document::Workspace]))
    }
}

fn reads(formula: &str, table: &BlockId) -> bool {
    Formula::parse(formula).is_ok_and(|parsed| {
        parsed
            .references()
            .any(|reference| matches!(reference.ids(), [first, _] if first == table.as_str()))
    })
}
