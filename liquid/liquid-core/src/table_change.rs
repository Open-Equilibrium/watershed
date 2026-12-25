use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::cell_writer::CellWriter;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::workspace_table::table_changed;
use crate::{
    BlockId, Cell, Document, Error, FieldId, FieldKind, NumberFormat, OptionId, RowId, Used, chart,
    database,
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
    pub count: Option<RowCount>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldChange {
    pub field: FieldId,
    pub added: bool,
    pub name: String,
    pub kind: FieldKind,
    #[serde(default)]
    pub several: bool,
    #[serde(default)]
    pub format: NumberFormat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<BlockId>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub formula: String,
    #[serde(default)]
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
    #[serde(default)]
    pub added: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<(FieldId, Cell)>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
}

impl RowChange {
    pub fn of(row: RowId, cells: Vec<(FieldId, Cell)>) -> Self {
        Self {
            row,
            added: false,
            cells,
            kept: false,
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
        let mut written = Written::default();
        for change in tables {
            written.absorb(self.write_table_change(change, by_person)?);
        }
        Ok(written)
    }

    pub(crate) fn write_table_change(
        &mut self,
        change: &TableChange,
        by_person: bool,
    ) -> Result<Written, Error> {
        let table = &change.table;
        self.table_index(table)?;
        let mut written = table_changed(table, None);
        let mut others: HashMap<&FieldId, HashSet<RowId>> = HashMap::new();
        if change.rows.iter().any(|row| row.kept) {
            let (_, index) = self.table_index(table)?;
            let turned = change.fields.iter().map(|it| &it.field);
            others.extend(turned.map(|field| (field, index.chosen_by_others(field))));
        }
        for field in &change.fields {
            let mut linked = false;
            if !field.added {
                let doc = self.table_doc(table)?;
                linked = database::link_target(doc, table, &field.field)?.is_some();
            }
            let (doc, index) = self.table_index(table)?;
            database::change_field(doc, index, table, field)?;
            if linked && field.link.is_none() {
                self.relink_table(table)?;
                written.absorb(table_changed(table, None).also(vec![Document::Workspace]));
            }
            if field.kind == FieldKind::Formula {
                written.absorb(self.write_set_formula(table, &field.field, &field.formula)?);
            }
            if let Some(target) = &field.link {
                written.absorb(self.write_set_field_link(table, &field.field, Some(target))?);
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
        for field in change.fields.iter().filter(|field| !field.added) {
            self.field_retyped(table, &field.field, &mut written)?;
        }
        for row in &change.rows {
            if row.added {
                let (doc, index) = self.table_index(table)?;
                database::add_row_as(doc, index, table, crate::Place::Last, &row.row)?;
            }
        }
        let turned = change.fields.iter().map(|field| &field.field);
        let writer = CellWriter::new(self.table_doc(table)?, table, turned.collect())?;
        for row in &change.rows {
            let (doc, index) = self.table_index(table)?;
            let cells = writer.row(doc, index, &row.row)?;
            let mut linked = Vec::new();
            for (field, value) in &row.cells {
                let by_person = match others.get(field) {
                    Some(others) if row.kept => !others.contains(&row.row),
                    _ => by_person,
                };
                if !writer.set(doc, index, &cells, field, (value, by_person))? {
                    linked.push((field, value, by_person));
                }
            }
            for (field, value, by_person) in linked {
                self.write_set_cell(table, &row.row, field, value, by_person)?;
            }
        }
        for row in &change.removed {
            let page = self.row_page(table, row)?;
            let (doc, index) = self.table_index(table)?;
            database::remove_row(doc, index, table, row)?;
            self.leave_row_page(&page, &mut written)?;
            written.index.extend(self.uncommented(&page)?);
        }
        Ok(written)
    }
}
