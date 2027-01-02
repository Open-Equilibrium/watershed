use std::collections::HashSet;

use crate::csv_file::write_line;
use crate::store::Store;
use crate::table_range::Shown;
use crate::{
    BlockId, Cell, CellRange, Error, Field, FieldId, FieldKind, NumberFormat, NumberStyle,
    Permission, RangeRow, RangeTable, Row, Value, Workspace,
};

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct TableExport {
    pub text: String,
    pub rows: usize,
    pub fields: usize,
    pub pages: usize,
    pub files: usize,
    pub other_zones: usize,
}

impl<S: Store> Workspace<S> {
    pub fn whole_table(&mut self, table: &BlockId) -> Result<(CellRange, Vec<String>), Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let (_, index) = self.table_index(table)?;
        let rows = index.row_ids().into_iter();
        let (fields, names) = database
            .fields
            .into_iter()
            .map(|it| (it.id, it.name))
            .unzip();
        let fields: Vec<FieldId> = fields;
        let range = CellRange {
            tables: vec![RangeTable {
                table: table.clone(),
                fields: fields.into_iter().map(Some).collect(),
            }],
            rows: rows.map(|row| RangeRow { table: 0, row }).collect(),
        };
        Ok((range, names))
    }

    pub fn export_cells(
        &mut self,
        reader: &Permission,
        range: &CellRange,
        names: &[String],
    ) -> Result<TableExport, Error> {
        let read = self.export_part(reader, range)?;
        let (export, _) = read
            .write(range, names, ExportFormat::Csv)
            .map_err(|_| Error::OutOfRange)?;
        Ok(export)
    }

    pub fn export_part(
        &mut self,
        reader: &Permission,
        range: &CellRange,
    ) -> Result<ExportPart, Error> {
        range.whole()?;
        if !matches!(reader, Permission::Owner) {
            for table in &range.tables {
                if !self.reads_scope(reader, &crate::role::Scope::Table(table.table.clone()))? {
                    return Err(crate::agent::unreadable());
                }
            }
        }
        let mut shown = self.range_shown(range, Some(reader))?;
        for (table, data) in range.tables.iter().zip(&mut shown) {
            let hidden = self.hidden_fields(reader, &table.table, &data.database, &[])?;
            data.database
                .fields
                .retain(|field| !hidden.contains(&field.id));
        }
        Ok(ExportPart(shown))
    }
}

pub struct ExportPart(Vec<Shown>);

pub enum ExportFormat {
    Preview,
    Csv,
    Excel(String),
}

impl ExportPart {
    pub fn write(
        self,
        range: &CellRange,
        names: &[String],
        format: ExportFormat,
    ) -> Result<(TableExport, Option<Vec<u8>>), String> {
        if names.len() != range.width() {
            return Err("Field names do not match the selection.".into());
        }
        let shown = self.0;
        let fields: Vec<_> = shown
            .iter()
            .map(|table| {
                table
                    .database
                    .fields
                    .iter()
                    .map(|field| (&field.id, field))
                    .collect::<std::collections::HashMap<_, _>>()
            })
            .collect();
        let field = |table: usize, at: usize| {
            fields[table]
                .get(range.tables[table].fields[at].as_ref()?)
                .copied()
        };
        let source = (0..range.width()).find(|at| {
            names[*at] == crate::joined::TABLE_NAME
                && range.tables.iter().all(|table| table.fields[*at].is_none())
        });
        let columns: Vec<_> = (0..range.width())
            .filter(|at| {
                Some(*at) == source
                    || (0..shown.len())
                        .filter_map(|table| field(table, *at))
                        .any(|field| field.kind != FieldKind::Button)
            })
            .collect();
        let source = columns.iter().position(|at| Some(*at) == source);
        let rows = range.distinct();
        let csv = matches!(format, ExportFormat::Csv);
        let mut book = match format {
            ExportFormat::Excel(_) if rows.len() > 1_048_575 => {
                return Err("Excel accepts at most 1,048,575 data rows. Choose CSV.".into());
            }
            ExportFormat::Excel(name) => Some(crate::excel::Workbook::new(name)),
            _ => None,
        };
        let mut export = TableExport {
            fields: columns.len(),
            ..TableExport::default()
        };
        let mut files = HashSet::new();
        let here = crate::device_zone();
        if csv {
            export.text.push('\u{feff}');
            write_line(
                &mut export.text,
                columns.iter().map(|at| names[*at].clone()),
            );
        }
        if let Some(book) = &mut book {
            book.header(&columns, names)?;
        }
        for RangeRow { table, row } in rows {
            let name = &shown[*table].database.name;
            let row = &shown[*table].rows[row];
            export.pages += usize::from(row.page);
            export.rows += 1;
            let cells = columns.iter().map(|at| field(*table, *at));
            if let Some(book) = &mut book {
                book.row(
                    export.rows + 1,
                    row,
                    cells.clone(),
                    source.map(|at| (at, name.as_str())),
                )?;
            }
            if csv {
                write_line(
                    &mut export.text,
                    cells.clone().enumerate().map(|(at, field)| {
                        if Some(at) == source {
                            name.clone()
                        } else {
                            field.map_or_else(String::new, |field| plain(field, row))
                        }
                    }),
                );
            }
            for field in cells.flatten() {
                match row.cell(&field.id) {
                    Some(Cell::Files(held)) => files.extend(
                        held.iter()
                            .cloned()
                            .map(|file| (file.attachment, file.name)),
                    ),
                    Some(Cell::Date(date))
                        if date.split_once('[').is_some_and(|(_, zone)| {
                            zone.strip_suffix(']') != Some(here.as_str())
                        }) =>
                    {
                        export.other_zones += 1
                    }
                    _ => {}
                }
            }
        }
        export.files = files.len();
        let book = book.map(crate::excel::Workbook::finish).transpose()?;
        Ok((export, book))
    }
}

pub(crate) fn plain(field: &Field, row: &Row) -> String {
    if let Some((_, linked)) = row.links.iter().find(|(id, _)| *id == field.id) {
        let mut names = linked.iter().map(|row| row.name.as_str());
        return match (field.several, linked.len()) {
            (false, 0 | 1) => names.next().unwrap_or_default().to_owned(),
            _ => crate::values::join_names(names),
        };
    }
    match row.cell(&field.id) {
        Some(Cell::Number(number)) => numeral(*number, &field.format),
        Some(Cell::Checkbox(ticked)) => ticked.to_string(),
        Some(Cell::Date(date)) => crate::zone::plain(date),
        Some(cell) => cell.text(field),
        None => match row.computed(&field.id) {
            Some(Value::Number(number)) => numeral(crate::formula::round15(*number), &field.format),
            Some(Value::Bool(yes)) => yes.to_string(),
            Some(value) => value.to_string(),
            None => String::new(),
        },
    }
}

fn numeral(number: f64, format: &NumberFormat) -> String {
    let number = number + 0.0;
    let decimals = match (&format.style, format.decimals) {
        (NumberStyle::Percent, _) => None,
        (NumberStyle::Currency(_), None) => Some(2),
        (_, decimals) => decimals,
    };
    let even = decimals.map(|decimals| format!("{number:.*}", usize::from(decimals)));
    let exact = |text: &String| text.parse() == Ok(number);
    even.filter(exact).unwrap_or_else(|| number.to_string())
}
