use std::collections::HashMap;

use crate::clipboard_cells::{MAX_PASTED_CELLS, copied, limit};
use crate::database::MAX_FIELDS;
use crate::paste_fit::{Column, Fit, Linked, Orders};
use crate::store::Store;
use crate::table_paste::{FIRST_FIELD, field_change, looks_like_names, new_field, numbered_name};
use crate::table_range::unique_name;
use crate::workspace::Written;
use crate::{
    Actor, Applied, BlockId, Cell, Clipboard, Created, Error, FieldId, FieldKind, Given, Mutation,
    Origin, PageId, Region, Request, RowChange, RowId, TableChange, ViewId, Workspace, find_kind,
    values,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MadeTable {
    pub applied: Applied,
    pub rows: usize,
}

impl<S: Store> Workspace<S> {
    pub fn paste_table(
        &mut self,
        actor: Actor,
        origin: Origin,
        (page, after): (&PageId, Option<&ViewId>),
        name: &str,
        clipboard: &Clipboard,
        region: &Region,
    ) -> Result<MadeTable, Error> {
        let copied = copied(clipboard)?;
        let mut rows = copied.rows;
        let named = rows.len() > 1
            && copied
                .named
                .unwrap_or_else(|| looks_like_names(&rows, region));
        let names = if named { rows.remove(0) } else { Vec::new() };
        let width = rows.first().map_or(0, Vec::len);
        if width == 0 {
            return Err(Error::NoChange);
        }
        if width > MAX_FIELDS {
            return Err(limit("fields", MAX_FIELDS));
        }
        if rows.len() * width > MAX_PASTED_CELLS {
            return Err(limit("cells", MAX_PASTED_CELLS));
        }
        let mut change = TableChange::of(BlockId::new()?);
        let mut taken: Vec<String> = Vec::new();
        let mut made: Vec<RowChange> = Vec::with_capacity(rows.len());
        for _ in &rows {
            made.push(RowChange {
                row: RowId::new()?,
                added: true,
                cells: Vec::with_capacity(width),
            });
        }
        let mut links = HashMap::new();
        for at in 0..width {
            let cells: Vec<Given> = rows.iter().map(|row| row[at].clone()).collect();
            let own = copied.columns.get(at);
            let known = own.map(|own| self.own_kind(own)).transpose()?.flatten();
            let found = known.unwrap_or_else(|| find_kind(&cells, region, &[]));
            let given = names.get(at).map(|name| name.text.trim());
            let numbered = match at {
                0 => FIRST_FIELD.to_owned(),
                _ => numbered_name(at),
            };
            let given = given.filter(|name| !name.is_empty()).unwrap_or(&numbered);
            let known: Vec<&str> = taken.iter().map(String::as_str).collect();
            let name = unique_name(&known, given);
            taken.push(name.clone());
            let field = new_field(name, found)?;
            if let Some(target) = field.link.clone().filter(|it| !links.contains_key(it)) {
                let names = self.linked_names(&target)?;
                links.insert(target, names);
            }
            let orders = Orders::of(&cells.iter().collect::<Vec<_>>(), region);
            let mut column = Column::of(0, field, at > 0);
            for (row, given) in made.iter_mut().zip(&cells) {
                let value = match self.fit((&mut column, &links), given, own, &orders, region)? {
                    Fit::Cell(cell) => cell,
                    Fit::Rows(linked) => {
                        let found = linked.iter().filter_map(|linked| match linked {
                            Linked::Row(row) => Some(row.as_str()),
                            Linked::Missing(_) | Linked::Several(_) => None,
                        });
                        let found: Vec<&str> = found.collect();
                        values::holding(FieldKind::Link, true, &found)
                    }
                    Fit::Not(_) => Cell::Empty,
                };
                if !matches!(value, Cell::Empty | Cell::Checkbox(false)) {
                    row.cells.push((column.field.id.clone(), value));
                }
            }
            change.options.append(&mut column.options);
            change.fields.push(field_change(&column.field, at > 0));
        }
        let rows = made.len();
        change.rows = made;
        let applied = self.apply(Request {
            actor,
            origin,
            mutation: Mutation::PasteTable {
                page: page.clone(),
                after: after.cloned(),
                name: name.to_owned(),
                change,
                id: None,
            },
        })?;
        Ok(MadeTable { applied, rows })
    }

    pub(crate) fn write_paste_table(
        &mut self,
        (page, after): (&PageId, Option<&ViewId>),
        name: &str,
        change: &TableChange,
        id: Option<&ViewId>,
    ) -> Result<Written, Error> {
        let table = &change.table;
        let mut written = self.write_filled_table((page, after), name, table, id)?;
        self.hold_new(&mut written);
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let first = database.fields.first().ok_or(Error::NotFound)?.id.clone();
        let mut change = change.clone();
        let given = change.fields.iter_mut().find(|field| !field.added);
        if let Some(given) = given {
            let named = std::mem::replace(&mut given.field, first.clone());
            let own = |id: &mut FieldId| {
                if *id == named {
                    *id = first.clone();
                }
            };
            change.options.iter_mut().for_each(|it| own(&mut it.field));
            let cells = change.rows.iter_mut().flat_map(|row| &mut row.cells);
            cells.for_each(|(field, _)| own(field));
        }
        let created: Option<Created> = written.created.take();
        written.absorb(self.write_table_change(&change)?);
        written.created = created;
        Ok(written)
    }
}
