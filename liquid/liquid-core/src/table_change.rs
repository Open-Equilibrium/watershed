use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::cell_writer::CellWriter;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::workspace_table::table_changed;
use crate::{
    BlockId, Cell, Document, Error, FieldId, FieldKind, NumberFormat, OptionId, Outside, RowId,
    RowMerge, Used, chart, database, due,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowCount {
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableChange {
    pub table: BlockId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<NewOption>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<RowChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<RowId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<RowMerge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<RowCount>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldChange {
    pub field: FieldId,
    pub added: bool,
    pub name: String,
    pub kind: FieldKind,
    pub several: bool,
    pub format: NumberFormat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<BlockId>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub formula: String,
    pub found: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewOption {
    pub field: FieldId,
    pub option: OptionId,
    pub name: String,
    pub color: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowChange {
    pub row: RowId,
    pub added: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<(FieldId, Cell)>,
    #[serde(skip)]
    pub(crate) kept: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outside: Option<Outside>,
}

impl RowChange {
    pub fn of(row: RowId, cells: Vec<(FieldId, Cell)>) -> Self {
        Self {
            row,
            added: false,
            cells,
            kept: false,
            outside: None,
        }
    }

    pub fn new(row: RowId, cells: Vec<(FieldId, Cell)>) -> Self {
        Self {
            added: true,
            ..Self::of(row, cells)
        }
    }
}

impl TableChange {
    pub fn of(table: BlockId) -> Self {
        Self {
            table,
            fields: Vec::new(),
            options: Vec::new(),
            rows: Vec::new(),
            removed: Vec::new(),
            merged: None,
            count: None,
        }
    }

    pub fn counted(&self) -> RowCount {
        self.count.clone().unwrap_or_else(|| {
            let added = self.rows.iter().filter(|row| row.added).count();
            RowCount {
                added,
                changed: self.rows.len() - added,
                removed: self.removed.len(),
            }
        })
    }

    pub(crate) fn recorded(self) -> Self {
        Self {
            count: Some(self.counted()),
            rows: Vec::new(),
            removed: Vec::new(),
            ..self
        }
    }
}

type Others<'a> = HashMap<&'a FieldId, HashSet<RowId>>;

impl<S: Store> Workspace<S> {
    pub(crate) fn write_set_formula(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        formula: &String,
    ) -> Result<Written, Error> {
        let template = self.table_template(table)?;
        self.formula_stays_in_template(formula, template.as_ref())?;
        database::set_formula(self.table_doc(table)?, table, field, formula)?;
        let reader = Used::Table(table.clone());
        chart::read_by(self, &reader, formula, table_changed(table, None))
    }

    pub(crate) fn write_change_tables(
        &mut self,
        tables: &[TableChange],
        by_person: bool,
    ) -> Result<Written, Error> {
        self.check_merged(tables)?;
        let mut written = Written::default();
        let mut kept = Vec::with_capacity(tables.len());
        for change in tables {
            kept.push(self.kept_by_others(change)?);
            self.write_fields(change, &mut written)?;
        }
        for change in tables {
            self.write_links(change, &mut written)?;
            self.write_new_rows(change)?;
        }
        for change in tables {
            for field in change.fields.iter().filter(|field| !field.added) {
                self.field_retyped(&change.table, &field.field, &mut written)?;
            }
        }
        for (change, others) in tables.iter().zip(&kept) {
            self.write_changed_cells(change, others, by_person)?;
            if !change.removed.is_empty() {
                written.absorb(self.write_remove_rows(&change.table, &change.removed)?);
            }
            if let Some(merge) = &change.merged {
                database::keep_row(self.table_doc(&change.table)?, &change.table, &merge.keep)?;
            }
        }
        Ok(written)
    }

    fn kept_by_others<'a>(&mut self, change: &'a TableChange) -> Result<Others<'a>, Error> {
        let mut others = Others::new();
        let (doc, index) = self.table_index(&change.table)?;
        if change.rows.iter().any(|row| row.kept) {
            let turned = change.fields.iter().map(|it| &it.field);
            others.extend(turned.map(|field| (field, index.chosen_by_others(field))));
            let dates = change.fields.iter().filter(|it| it.kind == FieldKind::Date);
            for date in dates.map(|it| &it.field) {
                let rows = change.rows.iter().map(|it| &it.row);
                let rows = rows.filter(|it| due::direct(doc, &change.table, it, date).is_none());
                others.entry(date).or_default().extend(rows.cloned());
            }
        }
        Ok(others)
    }

    fn write_fields(&mut self, change: &TableChange, written: &mut Written) -> Result<(), Error> {
        let table = &change.table;
        written.absorb(table_changed(table, None));
        for field in &change.fields {
            let mut linked = false;
            if !field.added {
                let doc = self.table_doc(table)?;
                linked = database::link_target(doc, table, &field.field)?.is_some();
            }
            let (doc, index) = self.table_index(table)?;
            database::change_field(doc, index, table, (field, &change.rows))?;
            if linked && field.link.is_none() {
                self.relink_table(table)?;
                written.absorb(table_changed(table, None).also(vec![Document::Workspace]));
            }
        }
        let doc = self.table_doc(table)?;
        for option in &change.options {
            database::add_option_as(
                doc,
                table,
                &option.field,
                &option.option,
                &option.name,
                option.color,
            )?;
        }
        Ok(())
    }

    fn write_links(&mut self, change: &TableChange, written: &mut Written) -> Result<(), Error> {
        let table = &change.table;
        for field in &change.fields {
            if field.kind == FieldKind::Formula {
                written.absorb(self.write_set_formula(table, &field.field, &field.formula)?);
            }
            if let Some(target) = &field.link {
                written.absorb(self.write_set_field_link(table, &field.field, Some(target))?);
            }
        }
        Ok(())
    }

    fn write_new_rows(&mut self, change: &TableChange) -> Result<(), Error> {
        for row in change.rows.iter().filter(|row| row.added) {
            let (doc, index) = self.table_index(&change.table)?;
            database::add_row_as(doc, index, &change.table, crate::Place::Last, &row.row)?;
        }
        Ok(())
    }

    fn write_changed_cells(
        &mut self,
        change: &TableChange,
        others: &Others,
        by_person: bool,
    ) -> Result<(), Error> {
        let table = &change.table;
        let turned = change.fields.iter().map(|field| &field.field);
        let writer = CellWriter::new(self.table_doc(table)?, table, turned.collect())?;
        for row in &change.rows {
            if let Some(progress) = &self.importing {
                progress.step()?;
            }
            let (doc, index) = self.table_index(table)?;
            let cells = writer.row(doc, index, &row.row)?;
            let mut linked = Vec::new();
            for (field, value) in &row.cells {
                if row.kept && index.cell(&row.row, field) == *value {
                    continue;
                }
                let by_person = match others.get(field) {
                    Some(others) if row.kept => !others.contains(&row.row),
                    _ => by_person,
                };
                if !writer.set(doc, index, &cells, field, (value, by_person))? {
                    linked.push((field, value, by_person));
                } else if row.kept && !by_person && matches!(value, Cell::Date(_)) {
                    due::carry(doc, &cells.entry, field, false)?;
                }
            }
            for (field, value, by_person) in linked {
                self.write_set_cell(table, &row.row, field, value, by_person)?;
            }
            if let Some(origin) = &row.outside {
                self.mark_origin((table, &row.row), origin)?;
            }
        }
        Ok(())
    }
}
