use std::collections::HashSet;
use std::sync::Arc;

use automerge::transaction::Transactable;

use crate::database::{self, Database};
use crate::database_query;
use crate::joined::{self, Joined, table_column};
use crate::model::{self, PAGE, TABLE, VIEWS};
use crate::order::Order;
use crate::store::Store;
use crate::workspace::Written;
use crate::workspace_table::table_changed;
use crate::{
    BlockId, Cell, Changed, ColumnMember, Created, Document, Error, FieldId, FieldKind, Filter,
    JoinedColumn, JoinedTables, MAX_VIEW_TABLES, Match, Mutation, OptionId, PageId, Permission,
    Place, RowId, RowQuery, TabSetup, View, ViewId, ViewRow, Workspace, values,
};

impl<S: Store> Workspace<S> {
    pub(crate) fn view_database(
        &mut self,
        page: &PageId,
        view: &ViewId,
        table: &BlockId,
    ) -> Result<Database, Error> {
        match self.joined_in(page, view)? {
            Some(_) => Ok(self
                .joined_plan(&Permission::Owner, page, view)?
                .database
                .clone()),
            None => database::live(self.table_doc(table)?, table),
        }
    }

    pub(crate) fn joined_in(
        &mut self,
        page: &PageId,
        view: &ViewId,
    ) -> Result<Option<Arc<Joined>>, Error> {
        let shown = self.view(page, view)?.ok_or(Error::NotFound)?;
        Ok(shown.joined)
    }

    fn put_joined(&mut self, page: &PageId, view: &ViewId, after: Joined) -> Result<(), Error> {
        let before = self.joined_in(page, view)?;
        let (doc, order) = self.page(page)?;
        let entry = model::live(doc, VIEWS, view.as_str()).ok_or(Error::NotFound)?;
        joined::write(doc, &entry, before.as_deref(), &after)?;
        order.set_joined(view, Some(Arc::new(after)));
        Ok(())
    }

    pub(crate) fn settle_joined(&mut self, page: &PageId, view: &ViewId) -> Result<(), Error> {
        let Some(before) = self.joined_in(page, view)? else {
            return Ok(());
        };
        let shown = self.joined_tables(&Permission::Owner, page, view)?;
        let mut after = (*before).clone();
        settle(&mut after, &shown);
        if after == *before {
            return Ok(());
        }
        self.put_joined(page, view, after)
    }

    pub(crate) fn whole_joined(
        &mut self,
        page: &PageId,
        view: &View,
    ) -> Result<Option<Joined>, Error> {
        let Some(joined) = &view.joined else {
            return Ok(None);
        };
        let shown = self.joined_tables(&Permission::Owner, page, &view.id)?;
        let mut whole = (**joined).clone();
        for column in &shown.columns {
            whole.hold(column);
            for value in &column.values {
                whole.hold_value(column, &value.value);
            }
        }
        Ok(Some(whole))
    }

    pub(crate) fn refuse_outside_view(&mut self, mutation: &Mutation) -> Result<(), Error> {
        let (page, view, tables, after) = match mutation {
            Mutation::JoinField {
                page, view, table, ..
            }
            | Mutation::JoinValue {
                page, view, table, ..
            } => (page, view, std::slice::from_ref(table), None),
            Mutation::AddColumn {
                page, view, tables, ..
            } => (page, view, tables.as_slice(), None),
            Mutation::AddViewRow {
                page,
                view,
                block,
                place,
                ..
            }
            | Mutation::MoveViewRow {
                page,
                view,
                block,
                place,
                ..
            } => (page, view, std::slice::from_ref(block), Some(place)),
            _ => return Ok(()),
        };
        let joined = self.joined_in(page, view)?.ok_or(Error::WrongKind)?;
        let beside = match after {
            Some(Place::After(row)) => Some(&row.table),
            _ => None,
        };
        if tables
            .iter()
            .chain(beside)
            .all(|table| joined.tables.contains(table))
        {
            Ok(())
        } else {
            Err(Error::NotFound)
        }
    }

    pub(crate) fn write_set_view_tables(
        &mut self,
        page: &PageId,
        view: &ViewId,
        tables: &[BlockId],
    ) -> Result<Written, Error> {
        let shown = self.view(page, view)?.ok_or(Error::NotFound)?;
        if shown.kind != crate::BlockKind::Database {
            return Err(Error::WrongKind);
        }
        let template = self.template_of(page)?;
        let mut seen = HashSet::new();
        let mut chosen: Vec<BlockId> = Vec::new();
        for table in tables {
            if !seen.insert(table) {
                continue;
            }
            if self.table_name(table)?.is_some() {
                self.stays_in_template(table, template.as_ref())?;
                chosen.push(table.clone());
            } else if !shown.tables().contains(table) {
                return Err(Error::NotFound);
            }
            if chosen.len() > MAX_VIEW_TABLES {
                return Err(Error::TooMany);
            }
        }
        let first = chosen.first().ok_or(Error::NotFound)?.clone();
        if shown.tables() == chosen {
            return Err(Error::NoChange);
        }
        match (&shown.joined, chosen.len()) {
            (None, 1) => return self.write_set_view_table(page, view, &first),
            (Some(_), 1) => return self.write_view_of_one(page, view, &first),
            _ => {}
        }
        let after = self.choosing(&shown, &chosen)?;
        let mut written = Written::views(page);
        if !after.tables.contains(&shown.block) {
            self.write_view_head(page, view, &shown.block, &first, &mut written)?;
        }
        let spelled = match (&shown.joined, self.database(&shown.block)?) {
            (None, Some(database)) => database_query::spelled(&database, &shown.tabs),
            _ => Vec::new(),
        };
        self.write_tabs(page, view, |doc, entry| {
            for (tab, setup) in &spelled {
                crate::tab::set(doc, entry, &tab.id, &tab.setup, setup)?;
            }
            Ok(None)
        })?;
        self.put_joined(page, view, after)?;
        self.settle_joined(page, view)?;
        Ok(written)
    }

    pub(crate) fn choosing(&mut self, shown: &View, tables: &[BlockId]) -> Result<Joined, Error> {
        let mut joined = match &shown.joined {
            Some(joined) => (**joined).clone(),
            None => {
                let doc = self.table_doc(&shown.block)?;
                beginning(&shown.block, &database::live(doc, &shown.block)?)
            }
        };
        joined.tables = tables.to_vec();
        Ok(joined)
    }

    pub(crate) fn write_view_head(
        &mut self,
        page: &PageId,
        view: &ViewId,
        from: &BlockId,
        to: &BlockId,
        written: &mut Written,
    ) -> Result<(), Error> {
        if self.table_name(from)?.is_some() {
            let old = self.table_doc(from)?;
            if let Some(entry) = model::live(old, VIEWS, view.as_str()) {
                model::mark_deleted(old, &entry)?;
            }
            written.touched.push(Document::Table(from.clone()));
            written.changed.push(Changed::Table(from.clone()));
        }
        model::insert(
            self.table_doc(to)?,
            VIEWS,
            view.as_str(),
            &[(PAGE, page.as_str())],
        )?;
        written.touched.push(Document::Table(to.clone()));
        written.changed.push(Changed::Table(to.clone()));
        let (doc, order) = self.page(page)?;
        let entry = model::live(doc, VIEWS, view.as_str()).ok_or(Error::NotFound)?;
        doc.put(&entry, TABLE, to.as_str())?;
        order.set_block(view, to);
        Ok(())
    }

    pub(crate) fn write_view_of_one(
        &mut self,
        page: &PageId,
        view: &ViewId,
        table: &BlockId,
    ) -> Result<Written, Error> {
        let shown = self.view(page, view)?.ok_or(Error::NotFound)?;
        let columns = self.joined_tables(&Permission::Owner, page, view)?.columns;
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let mut written = Written::views(page);
        if shown.block != *table {
            self.write_view_head(page, view, &shown.block, table, &mut written)?;
        }
        self.write_tabs(page, view, |doc, entry| {
            for tab in &shown.tabs {
                let mut own = owned(&tab.setup, table, &columns);
                own.filters.retain_mut(|filter| {
                    database_query::numbered(&database, std::slice::from_mut(filter)).is_ok()
                });
                let own = crate::tab::live(&database, &own);
                crate::tab::set(doc, entry, &tab.id, &tab.setup, &own)?;
            }
            joined::clear(doc, entry)?;
            Ok(None)
        })?;
        self.page(page)?.1.set_joined(view, None);
        Ok(written)
    }

    pub(crate) fn change_joined(
        &mut self,
        page: &PageId,
        view: &ViewId,
        change: impl FnOnce(&mut Joined, &JoinedTables) -> Result<(), Error>,
    ) -> Result<Written, Error> {
        let before = self.joined_in(page, view)?.ok_or(Error::WrongKind)?;
        let shown = self.joined_tables(&Permission::Owner, page, view)?;
        let mut after = (*before).clone();
        settle(&mut after, &shown);
        change(&mut after, &shown)?;
        self.put_joined(page, view, after)?;
        self.settle_joined(page, view)?;
        Ok(Written::views(page))
    }

    pub(crate) fn write_join_field(
        &mut self,
        page: &PageId,
        view: &ViewId,
        table: &BlockId,
        field: &FieldId,
        column: Option<&FieldId>,
    ) -> Result<Written, Error> {
        let known = database::live(self.table_doc(table)?, table)?;
        let known = known.field(field)?;
        let options: Vec<OptionId> = known
            .options
            .iter()
            .map(|option| option.id.clone())
            .collect();
        let plan = self.joined_plan(&Permission::Owner, page, view)?;
        let alike: Vec<ColumnMember> = plan
            .members
            .iter()
            .flat_map(|member| {
                let fields = member.database.fields.iter();
                let alike =
                    fields.filter(|other| joined::plain(&other.name) == joined::plain(&known.name));
                alike.map(|other| ColumnMember {
                    table: member.id.clone(),
                    field: other.id.clone(),
                })
            })
            .collect();
        self.change_joined(page, view, |joined, shown| {
            let holds = |column: &JoinedColumn| {
                column
                    .members
                    .iter()
                    .any(|member| member.table == *table && member.field == *field)
            };
            let from = shown.columns.iter().find(|column| holds(column));
            let from = from.ok_or(Error::NotFound)?;
            let title = &shown.columns[0].field.id;
            if from.field.id == *title {
                return Err(Error::WrongKind);
            }
            let to = match column {
                Some(id) => {
                    let to = shown.column(id)?;
                    if *id == *title || *id == table_column() || to.kind != from.kind {
                        return Err(Error::WrongKind);
                    }
                    joined.hold(to);
                    for member in &to.members {
                        if member.table == *table && member.field != *field {
                            let apart = shown.free_column(table, &member.field);
                            joined.place(table, &member.field, &apart);
                        }
                    }
                    id.clone()
                }
                None => {
                    for column in &shown.columns {
                        if column.members.iter().any(|member| alike.contains(member)) {
                            joined.hold(column);
                        }
                    }
                    let apart = shown.free_column(table, field);
                    joined.shown.insert(apart.clone(), from.shown);
                    apart
                }
            };
            if to != from.field.id {
                for option in &options {
                    joined.options.remove(&joined::key(table, option.as_str()));
                }
            }
            joined.place(table, field, &to);
            Ok(())
        })
    }

    pub(crate) fn write_join_value(
        &mut self,
        page: &PageId,
        view: &ViewId,
        table: &BlockId,
        option: &OptionId,
        value: Option<&OptionId>,
    ) -> Result<Written, Error> {
        self.change_joined(page, view, |joined, shown| {
            let column = shown
                .columns
                .iter()
                .find(|column| {
                    column
                        .values
                        .iter()
                        .any(|value| value.table == *table && value.option == *option)
                })
                .ok_or(Error::NotFound)?;
            let to = match value {
                Some(value) => {
                    let known = column.field.options.iter().any(|known| known.id == *value);
                    joined.hold_value(column, value);
                    known.then(|| value.clone()).ok_or(Error::NotFound)?
                }
                None => {
                    for value in &column.values {
                        joined.hold_value(column, &value.value);
                    }
                    shown.free_value(table, option)
                }
            };
            joined
                .options
                .insert(joined::key(table, option.as_str()), to);
            Ok(())
        })
    }

    pub(crate) fn write_name_column(
        &mut self,
        page: &PageId,
        view: &ViewId,
        column: &FieldId,
        name: &str,
    ) -> Result<Written, Error> {
        self.change_joined(page, view, |joined, shown| {
            shown.column(column)?;
            if name.trim().is_empty() {
                joined.names.remove(column);
            } else {
                joined.names.insert(column.clone(), name.trim().to_owned());
            }
            Ok(())
        })
    }

    pub(crate) fn write_show_column(
        &mut self,
        page: &PageId,
        view: &ViewId,
        column: &FieldId,
        on: bool,
    ) -> Result<Written, Error> {
        self.change_joined(page, view, |joined, shown| {
            if shown.column(column)?.field.id == shown.columns[0].field.id {
                return Err(Error::WrongKind);
            }
            joined.shown.insert(column.clone(), on);
            Ok(())
        })
    }

    pub(crate) fn write_order_values(
        &mut self,
        page: &PageId,
        view: &ViewId,
        column: &FieldId,
        values: &[OptionId],
    ) -> Result<Written, Error> {
        self.change_joined(page, view, |joined, shown| {
            let known = &shown.column(column)?.field;
            if known.kind != FieldKind::Select || *column == table_column() {
                return Err(Error::WrongKind);
            }
            if values
                .iter()
                .any(|value| known.options.iter().all(|option| option.id != *value))
            {
                return Err(Error::NotFound);
            }
            joined.values.insert(column.clone(), values.to_vec());
            Ok(())
        })
    }

    pub(crate) fn write_leave_view(
        &mut self,
        page: &PageId,
        view: &ViewId,
        table: &BlockId,
    ) -> Result<Written, Error> {
        let shown = self.view(page, view)?.ok_or(Error::NotFound)?;
        let joined = shown.joined.as_ref().ok_or(Error::WrongKind)?;
        let mut left = Vec::new();
        for known in shown.tables() {
            if known != table && self.table_name(known)?.is_some() {
                left.push(known.clone());
            }
        }
        let Some(first) = left.first().cloned() else {
            return self.write_remove_views(page, view, view);
        };
        if left.len() == 1 {
            return self.write_view_of_one(page, view, &first);
        }
        let mut after = (**joined).clone();
        let own = format!("{table}/");
        after.tables = left;
        after.fields.retain(|key, _| !key.starts_with(&own));
        after.options.retain(|key, _| !key.starts_with(&own));
        after.ranks.retain(|key, _| !key.starts_with(&own));
        let mut written = Written::views(page);
        if !after.tables.contains(&shown.block) {
            self.write_view_head(page, view, &shown.block, &first, &mut written)?;
        }
        self.put_joined(page, view, after)?;
        self.settle_joined(page, view)?;
        Ok(written)
    }

    pub(crate) fn write_add_column(
        &mut self,
        page: &PageId,
        view: &ViewId,
        tables: &[BlockId],
        name: &str,
        kind: FieldKind,
        column: Option<&FieldId>,
    ) -> Result<Written, Error> {
        if tables.is_empty() {
            return Err(Error::NotFound);
        }
        if kind == FieldKind::Id {
            return Err(Error::WrongKind);
        }
        let several = match column {
            Some(id) if kind == FieldKind::Select => {
                let shown = self.joined_tables(&Permission::Owner, page, view)?;
                shown.column(id)?.field.several
            }
            _ => false,
        };
        let mut made: Vec<(BlockId, FieldId)> = Vec::new();
        let mut written = Written::views(page);
        for table in tables {
            let doc = self.table_doc(table)?;
            let field = database::add_field(doc, table, Place::Last, name, kind)?;
            if several {
                database::hold_several(doc, table, &field)?;
            }
            written.absorb(table_changed(table, None));
            made.push((table.clone(), field));
        }
        let joined = self.change_joined(page, view, |joined, shown| {
            let to = match column {
                Some(id) => {
                    let to = shown.column(id)?;
                    if to.kind != Some(kind)
                        || to.members.iter().any(|member| {
                            tables.contains(&member.table)
                                && !made.contains(&(member.table.clone(), member.field.clone()))
                        })
                    {
                        return Err(Error::WrongKind);
                    }
                    joined.hold(to);
                    id.clone()
                }
                None => shown.free_column(&made[0].0, &made[0].1),
            };
            for (table, field) in &made {
                joined.place(table, field, &to);
            }
            joined.shown.insert(to, true);
            Ok(())
        })?;
        written.absorb(joined);
        written.created = made.pop().map(|(_, field)| Created::Field(field));
        Ok(written)
    }

    fn last_row(&mut self, page: &PageId, view: &ViewId) -> Result<Option<ViewRow>, Error> {
        let every = RowQuery {
            sorts: Vec::new(),
            filters: Vec::new(),
            unit: crate::GroupUnit::default(),
            within: Vec::new(),
            start: 0,
            limit: 0,
            search: None,
            totals: Vec::new(),
            empty_groups: None,
        };
        let plan = self.joined_plan(&Permission::Owner, page, view)?;
        let count = self.planned_rows(&plan, page, &every)?.count;
        let last = RowQuery {
            start: count.saturating_sub(1),
            limit: 1,
            ..every
        };
        let found = self.planned_rows(&plan, page, &last)?.rows.pop();
        Ok(found.map(|found| ViewRow {
            table: found.table,
            row: found.row.id,
        }))
    }

    fn sort_of(&mut self, at: &ViewRow) -> Result<String, Error> {
        let (_, index) = self.table_index(&at.table)?;
        let nth = *index.positions.get(&at.row).ok_or(Error::NotFound)?;
        Ok(index.rows[nth].sort.clone())
    }

    fn rank_row(
        &mut self,
        page: &PageId,
        view: &ViewId,
        moved: &ViewRow,
        after: Option<&ViewRow>,
    ) -> Result<(), Error> {
        let before = self.joined_in(page, view)?.ok_or(Error::WrongKind)?;
        let after = match after {
            Some(after) => Some((after, self.sort_of(after)?)),
            None => None,
        };
        let mut ranked = (*before).clone();
        ranked.move_after(moved, after)?;
        self.put_joined(page, view, ranked)
    }

    pub(crate) fn write_add_view_row(
        &mut self,
        page: &PageId,
        view: &ViewId,
        block: &BlockId,
        place: &Place<ViewRow>,
        cells: &[(FieldId, Cell)],
    ) -> Result<Written, Error> {
        let known = self.joined_in(page, view)?.ok_or(Error::WrongKind)?;
        let after = match place {
            Place::First => None,
            Place::After(row) => Some(row.clone()),
            Place::Last => match self.last_row(page, view)? {
                Some(last) => Some(last),
                None => {
                    return self.write(&Mutation::AddRow {
                        block: block.clone(),
                        place: Place::Last,
                        cells: cells.to_vec(),
                    });
                }
            },
        };
        let beside = after.as_ref().filter(|after| {
            after.table == *block && known.rank(after).is_none() && !known.anchors(after)
        });
        let native = beside.map_or(Place::Last, |after| Place::After(after.row.clone()));
        let mut written = self.write(&Mutation::AddRow {
            block: block.clone(),
            place: native,
            cells: cells.to_vec(),
        })?;
        if beside.is_none()
            && let Some(Created::Row(row)) = &written.created
        {
            let moved = ViewRow {
                table: block.clone(),
                row: row.clone(),
            };
            self.rank_row(page, view, &moved, after.as_ref())?;
            written.absorb(Written::views(page));
        }
        Ok(written)
    }

    pub(crate) fn write_move_view_row(
        &mut self,
        page: &PageId,
        view: &ViewId,
        (block, row): (&BlockId, &RowId),
        place: &Place<ViewRow>,
        drags: Vec<(&FieldId, Option<&Cell>, &Cell)>,
    ) -> Result<Written, Error> {
        let moved = ViewRow {
            table: block.clone(),
            row: row.clone(),
        };
        self.sort_of(&moved)?;
        let mut written = Written::views(page);
        for (field, from, to) in drags {
            written.absorb(self.write_drag(block, row, field, from, to)?);
        }
        let after = match place {
            Place::First => None,
            Place::After(row) => Some(row.clone()),
            Place::Last => self.last_row(page, view)?,
        };
        if after.as_ref() != Some(&moved) {
            self.rank_row(page, view, &moved, after.as_ref())?;
        }
        Ok(written)
    }

    pub(crate) fn register_joined(
        &mut self,
        page: &PageId,
        before: &[(ViewId, BlockId)],
    ) -> Result<Vec<Document>, Error> {
        let shown = Order::read(self.page_doc(page)?);
        let now = heads(&shown);
        let mut touched = Vec::new();
        for (view, head) in before {
            let kept = shown.view(view).is_some_and(|shown| shown.block == *head);
            if kept || self.table_name(head)?.is_none() {
                continue;
            }
            let doc = self.table_doc(head)?;
            if let Some(entry) = model::live(doc, VIEWS, view.as_str()) {
                model::mark_deleted(doc, &entry)?;
                touched.push(Document::Table(head.clone()));
            }
        }
        for (view, head) in now {
            if self.table_name(&head)?.is_none() {
                continue;
            }
            let doc = self.table_doc(&head)?;
            if model::live(doc, VIEWS, view.as_str()).is_none() {
                model::insert(doc, VIEWS, view.as_str(), &[(PAGE, page.as_str())])?;
                touched.push(Document::Table(head));
            }
        }
        Ok(touched)
    }

    pub(crate) fn joined_heads(&mut self, page: &PageId) -> Result<Vec<(ViewId, BlockId)>, Error> {
        Ok(heads(&Order::read(self.page_doc(page)?)))
    }
}

fn heads(order: &Order) -> Vec<(ViewId, BlockId)> {
    order
        .placed_views()
        .filter(|view| view.joined.is_some())
        .map(|view| (view.id.clone(), view.block.clone()))
        .collect()
}

fn beginning(table: &BlockId, database: &Database) -> Joined {
    let mut joined = Joined::default();
    for field in &database.fields {
        joined.place(table, &field.id, &field.id);
        joined.shown.insert(field.id.clone(), true);
        for option in &field.options {
            joined
                .options
                .insert(joined::key(table, option.id.as_str()), option.id.clone());
        }
    }
    joined
}

fn settle(joined: &mut Joined, shown: &JoinedTables) {
    for column in &shown.columns {
        if column.members.len() > 1 {
            joined.hold(column);
        }
        let mut seen = HashSet::new();
        for value in &column.values {
            if !seen.insert(&value.value) {
                joined.hold_value(column, &value.value);
            }
        }
    }
}

fn owned(setup: &TabSetup, table: &BlockId, columns: &[JoinedColumn]) -> TabSetup {
    let field = |column: &FieldId| {
        columns
            .iter()
            .find(|known| known.field.id == *column)?
            .members
            .iter()
            .find(|member| member.table == *table)
            .map(|member| member.field.clone())
    };
    let cell = |cell: &Cell| match cell {
        Cell::Select(value) => columns
            .iter()
            .flat_map(|column| &column.values)
            .find(|member| member.table == *table && member.value == *value)
            .map(|member| Cell::Select(member.option.clone())),
        cell => Some(cell.clone()),
    };
    let each = |given: &Cell| match given {
        Cell::Options(chosen) => {
            let chosen = chosen.iter().map(|value| Cell::Select(value.clone()));
            let native = chosen.filter_map(|value| cell(&value));
            let native = native.filter_map(|value| match value {
                Cell::Select(option) => Some(option),
                _ => None,
            });
            Cell::Options(native.collect())
        }
        given => given.clone(),
    };
    let group = setup.group.as_ref().and_then(field);
    let sub_group = setup.sub_group.as_ref().and_then(field);
    TabSetup {
        folded: if group.is_some() {
            setup.folded.iter().filter_map(cell).collect()
        } else {
            Vec::new()
        },
        empty_groups: setup
            .empty_groups
            .iter()
            .filter_map(|chosen| {
                Some(crate::EmptyGroups {
                    field: field(&chosen.field)?,
                    shown: chosen.shown,
                })
            })
            .collect(),
        group,
        sub_folded: if sub_group.is_some() {
            setup.sub_folded.iter().filter_map(cell).collect()
        } else {
            Vec::new()
        },
        sub_group,
        limits: setup
            .limits
            .iter()
            .filter_map(|limit| {
                Some(crate::GroupLimit {
                    field: field(&limit.field)?,
                    value: cell(&limit.value)?,
                    rows: limit.rows,
                })
            })
            .collect(),
        hidden: setup
            .hidden
            .iter()
            .filter_map(|group| {
                Some(crate::HiddenGroup {
                    field: field(&group.field)?,
                    value: cell(&group.value)?,
                })
            })
            .collect(),
        date: setup.date.as_ref().and_then(field),
        cards: setup
            .cards
            .as_ref()
            .map(|cards| cards.iter().filter_map(field).collect()),
        sorts: setup
            .sorts
            .iter()
            .filter_map(|sort| {
                Some(crate::Sort {
                    field: field(&sort.field)?,
                    descending: sort.descending,
                })
            })
            .collect(),
        filters: setup
            .filters
            .iter()
            .filter_map(|filter| {
                Some(Filter {
                    field: field(&filter.field)?,
                    matches: match &filter.matches {
                        Match::Is(value) => Match::Is(cell(value)?),
                        Match::IsNot(value) => Match::IsNot(cell(value)?),
                        Match::AnyOf(_) | Match::AllOf(_) | Match::NoneOf(_) => {
                            let found = filter.matches.with_values(each);
                            let left = found.values().map_or_else(Vec::new, values::ids);
                            if left.is_empty() {
                                return None;
                            }
                            found
                        }
                        matches => matches.clone(),
                    },
                })
            })
            .collect(),
        totals: setup
            .totals
            .iter()
            .filter_map(|total| {
                Some(crate::FieldTotal {
                    field: field(&total.field)?,
                    total: total.total.clone(),
                })
            })
            .collect(),
        ..setup.clone()
    }
}
