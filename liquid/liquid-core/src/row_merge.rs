use std::collections::BTreeSet;

use liquid_channel::Failure;
use serde::{Deserialize, Serialize};

use crate::assign::on_one_line;
use crate::automation::field_text;
use crate::cli::{Answer, Call, answer, usage};
use crate::cli_table::{field_named, settable};
use crate::role::Scope;
use crate::row_move::MAX_MOVED_ROWS;
use crate::store::Store;
use crate::{
    BlockId, Cell, Error, Field, FieldId, FieldKind, Found, Mutation, Permission, RowChange, RowId,
    TableChange, Workspace, values,
};

const SHOWN: usize = 200;
const UNREACHABLE: &str = "Nothing was merged. Something on the other row, or something that links to it, is out of reach. Ask the person.";
const CHANGED: &str =
    "These rows, or what links to them, changed since the merge was asked for. Ask for it again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Prefer {
    Keep,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowMerge {
    pub keep: RowId,
    pub other: RowId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all: Option<Prefer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<(FieldId, Prefer)>,
}

impl RowMerge {
    fn prefers(&self, field: &FieldId) -> Option<Prefer> {
        let named = self.fields.iter().find(|(known, _)| known == field);
        named.map(|(_, prefer)| *prefer).or(self.all)
    }
}

pub(crate) fn merge_in(tables: &[TableChange]) -> Option<(&BlockId, &RowMerge)> {
    tables
        .iter()
        .find_map(|it| Some((&it.table, it.merged.as_ref()?)))
}

fn unreachable() -> Error {
    Error::Refused(UNREACHABLE.into())
}

fn stopped(why: &str) -> Error {
    Error::Refused(format!("Nothing was merged. {why}"))
}

fn joined(field: &Field, kept: &Cell, other: Cell) -> Option<Cell> {
    match (kept, other) {
        (Cell::Empty, other) => Some(other),
        (Cell::Files(kept), Cell::Files(other)) => {
            let new = other.into_iter().filter(|file| !kept.contains(file));
            Some(Cell::Files(kept.iter().cloned().chain(new).collect()))
        }
        (kept, other) if field.several && values::holds_values(field.kind) => {
            let holds = (field.kind, true);
            Some(values::changed(holds, Some(kept), &other, &Cell::Empty))
        }
        _ => None,
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn check_merged(&mut self, tables: &[TableChange]) -> Result<(), Error> {
        let Some((table, merge)) = merge_in(tables) else {
            return Ok(());
        };
        match self.merged_tables(&Permission::Owner, table, merge) {
            Ok(now) if now == tables => Ok(()),
            Ok(_) | Err(Error::Refused(_) | Error::NotFound) => Err(Error::Refused(CHANGED.into())),
            Err(error) => Err(error),
        }
    }

    fn merged_tables(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        merge: &RowMerge,
    ) -> Result<Vec<TableChange>, Error> {
        self.check_other(reader, table, merge)?;
        let mut tables = self.relinked(reader, table, merge)?;
        let cells = self.merged_cells(reader, table, merge)?;
        let own = tables.iter().position(|it| it.table == *table);
        let mut own = own.map_or_else(|| TableChange::of(table.clone()), |at| tables.remove(at));
        if !cells.is_empty() {
            own.rows.push(RowChange::of(merge.keep.clone(), cells));
        }
        own.removed.push(merge.other.clone());
        own.merged = Some(merge.clone());
        tables.push(own);
        Ok(tables)
    }

    fn check_other(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        RowMerge { keep, other, .. }: &RowMerge,
    ) -> Result<(), Error> {
        self.refuse_starting(reader, table, &[keep.clone(), other.clone()], false)?;
        let page = self.row_page(table, other)?;
        let (_, index) = self.table_index(table)?;
        let written = index.at(other).is_some_and(|row| row.written);
        if written || self.earlier_page(&page)?.is_some() {
            return Err(stopped(
                "The other row has a Page with content. Take that into the kept row's Page first.",
            ));
        }
        if self.commented()?.on(&page).next().is_some() {
            return Err(stopped("The other row has comments. They would be lost."));
        }
        let words = [page.to_string()];
        if self.store.every_match(&words, Found::Link)?.is_empty() {
            return Ok(());
        }
        Err(match self.linking_places(reader, &page)?.is_empty() {
            true => unreachable(),
            false => stopped(&format!(
                "A Page or comment links to the other row: page read {other} --linked-from names it. Link it to the kept row first."
            )),
        })
    }

    fn merged_cells(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        merge: &RowMerge,
    ) -> Result<Vec<(FieldId, Cell)>, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let hidden = self.hidden_fields(reader, table, &database, &[])?;
        let (keep, other) = (&merge.keep, &merge.other);
        let mut cells = Vec::new();
        let mut differ = Vec::new();
        for field in &database.fields {
            if !settable(field.kind) && !matches!(field.kind, FieldKind::File | FieldKind::Agent) {
                continue;
            }
            let (_, index) = self.table_index(table)?;
            index.cells(keep).ok_or(Error::NotFound)?;
            let mut held = [keep, other].map(|row| index.cell(row, &field.id));
            if hidden.contains(&field.id) && held[1] != Cell::Empty {
                return Err(unreachable());
            }
            let before = held[0].clone();
            let named = field.link.as_ref() == Some(table)
                && matches!(&before, Cell::Links(rows) if rows.contains(other));
            for (at, cell) in held.iter_mut().enumerate() {
                match cell {
                    Cell::Empty if field.kind == FieldKind::Checkbox => {
                        *cell = Cell::Checkbox(false);
                    }
                    Cell::Text(text) if text.is_empty() => *cell = Cell::Empty,
                    Cell::Links(rows) if field.link.as_ref() == Some(table) => {
                        rows.retain(|row| row != other && (at == 0 || row != keep));
                    }
                    _ => {}
                }
                if field.link.is_some() {
                    self.drop_gone_links(table, &field.id, cell, &Cell::Empty)?;
                }
            }
            let [kept, other] = held;
            if other == Cell::Empty || kept == other {
                if named {
                    cells.push((field.id.clone(), kept));
                }
                continue;
            }
            if field.kind == FieldKind::Agent {
                return Err(stopped("The other row is assigned to an agent."));
            }
            let value = joined(field, &kept, other.clone());
            match (value, merge.prefers(&field.id)) {
                (Some(value), _) if value == before => {}
                (Some(value), _) => cells.push((field.id.clone(), value)),
                (None, Some(Prefer::Keep)) => {}
                (None, Some(Prefer::Other)) => cells.push((field.id.clone(), other)),
                (None, None) => differ.push(field),
            }
        }
        if differ.is_empty() {
            return Ok(cells);
        }
        let shown = [
            self.shown_row(reader, table, keep)?,
            self.shown_row(reader, table, other)?,
        ];
        let told = differ.iter().map(|field| {
            let [kept, other] = shown.each_ref().map(|row| {
                let text = match field.kind {
                    FieldKind::Checkbox => {
                        (row.cell(&field.id) == Some(&Cell::Checkbox(true))).to_string()
                    }
                    _ => field_text(field, row),
                };
                on_one_line(&text, SHOWN)
            });
            format!("{}: “{kept}” (keep), “{other}” (other)", field.name)
        });
        let told = told.collect::<Vec<_>>().join("; ");
        Err(stopped(&format!(
            "The rows hold different values. {told}. Choose with --prefer keep or --prefer other for all of them, or --prefer <field>=other for one."
        )))
    }

    fn relinked(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        RowMerge { keep, other, .. }: &RowMerge,
    ) -> Result<Vec<TableChange>, Error> {
        let only = BTreeSet::from([other.clone()]);
        let mut tables = Vec::new();
        for linker in self.link_dependents(table)? {
            let mut linking = self.linking_cells(&linker, table, Some(&only))?;
            linking.retain(|(_, row)| linker != *table || row != keep && row != other);
            if linking.is_empty() {
                continue;
            }
            let database = self.database(&linker)?.ok_or(Error::NotFound)?;
            let hidden = self.hidden_fields(reader, &linker, &database, &[])?;
            let allows = self.permission_allows(reader, &Scope::Table(linker.clone()))?;
            let edits = allows.read && (allows.apply || allows.propose);
            if !edits || linking.iter().any(|(field, _)| hidden.contains(field)) {
                return Err(unreachable());
            }
            linking.sort_by(|(_, one), (_, other)| one.cmp(other));
            let mut change = TableChange::of(linker.clone());
            for (field, row) in linking {
                if database.field(&field)?.link.as_ref() != Some(table) {
                    return Err(stopped(
                        "A field that links to the Table the other row came from names it.",
                    ));
                }
                let (_, index) = self.table_index(&linker)?;
                let held = index.cell(&row, &field);
                let (from, to) = (other.as_str(), keep.as_str());
                let named = values::ids(&held).into_iter();
                let named = values::distinct(named.map(|id| if id == from { to } else { id }));
                let mut value = values::holding(FieldKind::Link, true, &named);
                self.drop_gone_links(&linker, &field, &mut value, &Cell::Empty)?;
                match change.rows.last_mut().filter(|last| last.row == row) {
                    Some(last) => last.cells.push((field, value)),
                    None => change.rows.push(RowChange::of(row, vec![(field, value)])),
                }
            }
            tables.push(change);
        }
        Ok(tables)
    }

    pub(crate) fn row_merge(&mut self, call: &mut Call) -> Answer {
        let (table, keep) = self.row_to_move(call, call.required("keep")?)?;
        let (there, other) = self.row_to_move(call, call.required("other")?)?;
        if table != there || keep == other {
            return Err(usage("A merge takes two different rows of one Table."));
        }
        let database = self.database(&table)?.ok_or(Error::NotFound)?;
        let (mut all, mut fields) = (None, Vec::new());
        for given in call.strings("prefer")? {
            let (field, side) = match given.rsplit_once('=') {
                Some((field, side)) => (Some(field_named(&database, field)?), side),
                None => (None, given),
            };
            let side = match side {
                "keep" => Prefer::Keep,
                "other" => Prefer::Other,
                _ => return Err(usage("--prefer takes keep, other or field=other.")),
            };
            match field {
                Some(field) => fields.push((field.id.clone(), side)),
                None => all = Some(side),
            }
        }
        let merge = RowMerge {
            keep,
            other,
            all,
            fields,
        };
        let tables = self.merged_tables(call.permission, &table, &merge)?;
        if tables.iter().map(|it| it.rows.len()).sum::<usize>() > MAX_MOVED_ROWS {
            let told = format!("One merge changes at most {MAX_MOVED_ROWS} rows.");
            return Err(Failure::limit("limit", told, MAX_MOVED_ROWS, None));
        }
        Ok(answer(
            &self.write_as(call, Mutation::ChangeTables { tables })?,
        ))
    }
}
