use serde::{Deserialize, Serialize};

use crate::cell_writer::CellWriter;
use crate::database_query::search_rows;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::workspace_table::table_changed;
use crate::{
    BlockId, Cell, Document, Error, FieldId, FieldKind, NumberFormat, OptionId, Permission, RowId,
    Used, chart, database, values,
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

    fn keep_shown_text(&mut self, table: &BlockId, field: &FieldId) -> Result<(), Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
        let (_, index) = self.table_index(table)?;
        let mut rows = search_rows(index, &live, None);
        self.fill_rows(&Permission::Owner, table, &mut rows)?;
        let texts = rows.into_iter().filter_map(|row| {
            let linked = row.links.iter().find(|(id, _)| id == field);
            let text = match linked {
                Some((_, linked)) => {
                    values::join_names(linked.iter().map(|linked| linked.name.as_str()))
                }
                None => row.computed(field)?.to_string(),
            };
            (!text.is_empty()).then_some((row.id, text))
        });
        let texts = texts.collect();
        let (doc, index) = self.table_index(table)?;
        database::turn_into_text(doc, index, table, field, texts)
    }

    pub(crate) fn write_change_tables(&mut self, tables: &[TableChange]) -> Result<Written, Error> {
        let mut written = Written::default();
        for change in tables {
            written.absorb(self.write_table_change(change)?);
        }
        Ok(written)
    }

    pub(crate) fn write_table_change(&mut self, change: &TableChange) -> Result<Written, Error> {
        let table = &change.table;
        self.table_index(table)?;
        let mut written = table_changed(table, None);
        for field in &change.fields {
            let mut linked = false;
            if !field.added {
                let doc = self.table_doc(table)?;
                linked = database::link_target(doc, table, &field.field)?.is_some();
                let from = database::field_kind(doc, table, &field.field)?;
                let shows = matches!(from, FieldKind::Link | FieldKind::Formula);
                if shows && database::convertible(field.kind) {
                    self.keep_shown_text(table, &field.field)?;
                }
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
        for row in &change.rows {
            if row.added {
                let (doc, index) = self.table_index(table)?;
                database::add_row_as(doc, index, table, crate::Place::Last, &row.row)?;
            }
        }
        let writer = CellWriter::new(self.table_doc(table)?, table)?;
        for row in &change.rows {
            let (doc, index) = self.table_index(table)?;
            let cells = writer.row(doc, index, &row.row)?;
            let mut others = Vec::new();
            for (field, value) in &row.cells {
                if !writer.set(doc, index, &cells, field, value)? {
                    others.push((field, value));
                }
            }
            for (field, value) in others {
                self.write_set_cell(table, &row.row, field, value)?;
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
