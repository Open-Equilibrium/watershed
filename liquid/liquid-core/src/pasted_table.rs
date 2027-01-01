use std::collections::HashMap;

use crate::clipboard_cells::{TableCells, limit, one_change};
use crate::database::MAX_FIELDS;
use crate::paste_fit::{Column, Fit, Linked, Names, Orders};
use crate::store::Store;
use crate::table_paste::{FIRST_FIELD, field_change, looks_like_names, new_field, numbered_name};
use crate::table_range::unique_name;
use crate::workspace::Written;
use crate::{
    Actor, Applied, BlockId, Cell, Created, Error, FieldId, FieldKind, Given, Mutation, Origin,
    PageId, Region, Request, RowChange, RowId, TableChange, ViewId, Workspace, find_kind, values,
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
        (page, after, replace): (&PageId, Option<&ViewId>, Option<&ViewId>),
        name: &str,
        TableCells(copied): TableCells,
        region: &Region,
    ) -> Result<MadeTable, Error> {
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
        one_change(rows.len(), width)?;
        let mut change = TableChange::of(BlockId::new()?);
        let mut taken: Vec<String> = Vec::new();
        let mut made: Vec<RowChange> = Vec::with_capacity(rows.len());
        for _ in &rows {
            made.push(RowChange::new(RowId::new()?, Vec::with_capacity(width)));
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
            let mut whole = None;
            for found in [found, FieldKind::Text.into()] {
                let field = new_field(name.clone(), found)?;
                if let Some(target) = field.link.clone().filter(|it| !links.contains_key(it)) {
                    let names = self.linked_names(&target)?;
                    links.insert(target, names);
                }
                let mut column = Column::of(0, field, at > 0);
                let place = (&mut column, &links);
                if let Some(values) = self.whole_column(place, &cells, region)? {
                    whole = Some((column, values));
                    break;
                }
            }
            let (mut column, values) = whole.ok_or(Error::WrongKind)?;
            for ((row, value), given) in made.iter_mut().zip(values).zip(&cells) {
                if value != Cell::Empty {
                    if given.outside.is_some() && value.keeps_copied_text() {
                        row.outside.clone_from(&given.outside);
                    }
                    row.cells.push((column.field.id.clone(), value));
                }
            }
            change.options.append(&mut column.options);
            change.fields.push(field_change(&column.field, at > 0));
        }
        let rows = made.len();
        change.rows = made;
        let applied = self.insert(
            Request {
                actor,
                origin,
                mutation: Mutation::PasteTable {
                    page: page.clone(),
                    after: after.cloned(),
                    name: name.to_owned(),
                    change,
                    id: None,
                },
            },
            replace,
        )?;
        Ok(MadeTable { applied, rows })
    }

    fn whole_column(
        &mut self,
        (column, links): (&mut Column, &HashMap<BlockId, Names>),
        cells: &[Given],
        region: &Region,
    ) -> Result<Option<Vec<Cell>>, Error> {
        let orders = Orders::of(&cells.iter().collect::<Vec<_>>(), region);
        let mut values = Vec::with_capacity(cells.len());
        for given in cells {
            let value = match self.fit((&mut *column, links), given, &orders, region)? {
                Fit::Cell(cell) => Some(cell),
                Fit::Rows(linked) => {
                    let found = linked.iter().map(|linked| match linked {
                        Linked::Row(row) => Some(row.as_str()),
                        Linked::Missing(_) | Linked::Several(_) => None,
                    });
                    let found: Option<Vec<&str>> = found.collect();
                    found.map(|found| values::holding(FieldKind::Link, true, &found))
                }
                Fit::Not(_) => None,
            };
            let Some(value) = value else {
                return Ok(None);
            };
            values.push(value);
        }
        Ok(Some(values))
    }

    pub(crate) fn write_paste_table(
        &mut self,
        (page, after): (&PageId, Option<&ViewId>),
        name: &str,
        (change, by_person): (&TableChange, bool),
        id: Option<&ViewId>,
    ) -> Result<Written, Error> {
        let mut written = self.write_filled_table((page, after), name, &change.table, id)?;
        self.hold_new(&mut written);
        let mut change = change.clone();
        self.onto_first_field(&mut change)?;
        let created: Option<Created> = written.created.take();
        written.absorb(self.write_change_tables(std::slice::from_ref(&change), by_person)?);
        written.created = created;
        Ok(written)
    }

    pub(crate) fn onto_first_field(&mut self, change: &mut TableChange) -> Result<(), Error> {
        let database = self.database(&change.table)?.ok_or(Error::NotFound)?;
        let first = database.fields.first().ok_or(Error::NotFound)?.id.clone();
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
        Ok(())
    }
}
