use liquid_core::{
    CellRange, ColumnCheck, ColumnMisfit, ColumnTo, ImportMisfit, ImportPlace, Imported,
    ImportedTable, SheetCheck, TableExport,
};

use super::cells::misfit;
use super::{Mirror, mirrors, same_kinds};
use crate::api::cells::{BridgeCellRange, BridgeRangeRow, BridgeRangeTable};
use crate::api::table_files::{
    BridgeColumnCheck, BridgeColumnMisfit, BridgeColumnTo, BridgeImportMisfit, BridgeImportPlace,
    BridgeImported, BridgeImportedTable, BridgeSheetCheck, BridgeTableExport,
};
use crate::given::given;

same_kinds! {
    BridgeImportMisfit = ImportMisfit { AsText, Empty, AddRows }
}

mirrors! {
    (imported: Imported) -> BridgeImported {
        sheets: imported.check.sheets.mirror(),
        fits: imported.check.fits,
        automations: imported.check.automations,
        applied, tables,
    }
    (sheet: SheetCheck) -> BridgeSheetCheck {
        separator: sheet.separator.map(String::from),
        others: sheet.others.into_iter().map(String::from).collect(),
        added: sheet.new.mirror(),
        file, total, rows, named, into, unmatched, columns, changed, same, unknown, unknowns, doubled, doubles, left,
        twice, several, clashes, unclosed,
    }
    (column: ColumnCheck) -> BridgeColumnCheck {
        to: match column.to {
            ColumnTo::LeaveOut => BridgeColumnTo::LeaveOut,
            ColumnTo::New => BridgeColumnTo::New,
            ColumnTo::Field(_) => BridgeColumnTo::Field,
        },
        kind: column.kind.kind.mirror(),
        unsure: column.kind.unsure,
        decimal: column.decimal.into(),
        fills_itself: column.fills_itself.is_some(),
        name, filled, alike, cut, field, options, day_first, errors, times, misfit,
    }
    (table: ImportedTable) -> BridgeImportedTable { table, name, added, changed, values }
    (export: TableExport) -> BridgeTableExport {
        bytes: export.text.into_bytes(),
        rows, fields, pages, files,
    }
}

impl Mirror<BridgeColumnMisfit> for ColumnMisfit {
    fn mirror(self) -> BridgeColumnMisfit {
        let (problem, table) = misfit(&self.problem);
        BridgeColumnMisfit {
            problem,
            table,
            count: self.count.mirror(),
            examples: self.examples,
            as_text: self.as_text,
            answer: self.answer.mirror(),
        }
    }
}

impl Mirror<BridgeCellRange> for CellRange {
    fn mirror(self) -> BridgeCellRange {
        let tables = self.tables.into_iter().map(|it| BridgeRangeTable {
            table: it.table.mirror(),
            fields: it.fields.mirror(),
        });
        let rows = self.rows.into_iter().map(|it| BridgeRangeRow {
            table: it.table.mirror(),
            row: it.row.mirror(),
        });
        BridgeCellRange {
            tables: tables.collect(),
            rows: rows.collect(),
        }
    }
}

impl BridgeImportPlace {
    pub(crate) fn to_core(&self) -> Result<ImportPlace, String> {
        Ok(match &self.page {
            Some(page) => ImportPlace::Page {
                page: given(page, "page")?,
                after: None,
            },
            None => ImportPlace::Area {
                area: given(&self.area, "area")?,
                parent: given(&self.parent, "parent")?,
            },
        })
    }
}
