use std::collections::HashSet;

use crate::csv_file::write_line;
use crate::store::Store;
use crate::table_range::Shown;
use crate::{
    BlockId, Cell, CellRange, Error, Field, FieldId, FieldKind, NumberFormat, NumberStyle,
    Permission, RangeRow, RangeTable, Row, Value, Workspace,
};

#[derive(Clone, Debug, PartialEq, Eq)]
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
        range.whole()?;
        if names.len() != range.width() {
            return Err(Error::OutOfRange);
        }
        let shown = self.range_shown(range, Some(reader))?;
        let field = |table: usize, at: usize| {
            let id = range.tables[table].fields[at].as_ref()?;
            let mut fields = shown[table].database.fields.iter();
            fields.find(|field| field.id == *id)
        };
        let holds = |at: &usize| {
            let mut fields = (0..shown.len()).filter_map(|table| field(table, *at));
            fields.any(|field| field.kind != FieldKind::Button)
        };
        let columns: Vec<usize> = (0..range.width()).filter(holds).collect();
        let rows = range.distinct();
        let mut export = TableExport {
            text: String::from('\u{feff}'),
            rows: rows.len(),
            fields: columns.len(),
            pages: 0,
            files: 0,
            other_zones: 0,
        };
        let here = crate::device_zone();
        let header = columns.iter().map(|at| names[*at].clone());
        write_line(&mut export.text, header);
        let mut files = HashSet::new();
        for RangeRow { table, row } in rows {
            let Shown { rows, .. } = &shown[*table];
            let row = &rows[row];
            export.pages += usize::from(row.page);
            let cells = columns.iter().map(|at| {
                let Some(field) = field(*table, *at) else {
                    return String::new();
                };
                if let Some(Cell::Files(held)) = row.cell(&field.id) {
                    let held = held.iter().cloned();
                    files.extend(held.map(|file| (file.attachment, file.name)));
                }
                if let Some(Cell::Date(date)) = row.cell(&field.id)
                    && let Some((_, zone)) = date.split_once('[')
                    && zone.strip_suffix(']') != Some(&here)
                {
                    export.other_zones += 1;
                }
                plain(field, row)
            });
            write_line(&mut export.text, cells);
        }
        export.files = files.len();
        Ok(export)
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
