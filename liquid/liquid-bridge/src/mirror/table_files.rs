use liquid_core::{
    CellRange, ColumnCheck, ColumnChoice, ColumnMisfit, ColumnTo, FieldId, FoundKind, ImportCheck,
    ImportChoices, ImportMisfit, ImportPlace, Imported, ImportedCell, ImportedChange,
    ImportedTable, NumberFormat, PasteMisfit, SameRows, SheetCheck, SheetChoices, TableExport,
    WouldStart,
};

use super::cells::misfit;
use super::{Mirror, mirrors, same_kinds};
use crate::api::cells::{BridgeCellRange, BridgeRangeRow, BridgeRangeTable};
use crate::api::table_files::{
    BridgeColumnCheck, BridgeColumnChoice, BridgeColumnMisfit, BridgeColumnTo, BridgeImportCheck,
    BridgeImportChoices, BridgeImportMisfit, BridgeImportPlace, BridgeImportedCell,
    BridgeImportedChange, BridgeImportedTable, BridgeImportedTables, BridgeSheetCheck,
    BridgeSheetChoices, BridgeTableExport, BridgeWouldStart,
};
use crate::given::{each, given};

same_kinds! {
    BridgeImportMisfit = ImportMisfit { AsText, Empty, AddRows }
}

mirrors! {
    (check: ImportCheck) -> BridgeImportCheck { digest, sheets, rows, fits, automations }
    (start: WouldStart) -> BridgeWouldStart { name, rows, at_most }
    (sheet: SheetCheck) -> BridgeSheetCheck {
        separator: sheet.separator.map(String::from),
        others: sheet.others.into_iter().map(String::from).collect(),
        added: sheet.new.mirror(),
        name, file, total, rows, skip, named, into, id, table, columns, same_by, changed, same,
        unnamed, left, twice, several, clashes, changes,
    }
    (column: ColumnCheck) -> BridgeColumnCheck {
        to: match column.to {
            ColumnTo::LeaveOut => BridgeColumnTo::LeaveOut,
            ColumnTo::New => BridgeColumnTo::New,
            ColumnTo::Field(_) => BridgeColumnTo::Field,
        },
        into: match column.to {
            ColumnTo::Field(field) => Some(field.mirror()),
            _ => None,
        },
        kind: column.kind.kind.mirror(),
        address: column.kind.format.address().mirror(),
        several: column.kind.several,
        format: column.kind.format.mirror(),
        table: column.kind.table.mirror(),
        unsure: column.kind.unsure,
        decimal: column.decimal.into(),
        fills_itself: column.fills_itself.is_some(),
        name, samples, field, linked, options, day_first, errors, times, misfit,
    }
    (change: ImportedChange) -> BridgeImportedChange { row, cells }
    (change: ImportedCell) -> BridgeImportedCell { new_value: change.new, field, kind, old }
    (table: ImportedTable) -> BridgeImportedTable { table, name, added, changed }
    (export: TableExport) -> BridgeTableExport {
        bytes: export.text.into_bytes(),
        rows, fields, pages, files,
    }
}

impl Mirror<BridgeColumnMisfit> for ColumnMisfit {
    fn mirror(self) -> BridgeColumnMisfit {
        let may_add = matches!(self.problem, PasteMisfit::Missing { may_add: true, .. });
        let (problem, table) = misfit(&self.problem);
        BridgeColumnMisfit {
            problem,
            table,
            may_add,
            count: self.count.mirror(),
            examples: self.examples,
            as_text: self.as_text,
            answer: self.answer.mirror(),
        }
    }
}

impl Mirror<BridgeImportedTables> for Imported {
    fn mirror(self) -> BridgeImportedTables {
        match self {
            Self::Changed(check) => BridgeImportedTables {
                changed: Some(check.mirror()),
                applied: None,
                tables: Vec::new(),
            },
            Self::Done { applied, tables } => BridgeImportedTables {
                changed: None,
                applied: Some(applied.mirror()),
                tables: tables.mirror(),
            },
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

impl BridgeImportChoices {
    pub(crate) fn to_core(&self) -> Result<ImportChoices, String> {
        Ok(ImportChoices {
            sheets: each(&self.sheets, sheet)?,
            starts: self.starts,
        })
    }
}

fn sheet(choices: &BridgeSheetChoices) -> Result<SheetChoices, String> {
    let by: Option<FieldId> = given(&choices.same_by, "same_by")?;
    let same = match choices.add_all {
        true => Some(SameRows::AddAll),
        false => by.map(SameRows::By),
    };
    Ok(SheetChoices {
        skip: choices.skip,
        separator: choices.separator.as_ref().and_then(|it| it.chars().next()),
        named: choices.named,
        into: given(&choices.into, "into")?,
        same,
        columns: each(&choices.columns, column)?,
    })
}

fn column(choice: &BridgeColumnChoice) -> Result<ColumnChoice, String> {
    let to = match choice.to {
        Some(BridgeColumnTo::LeaveOut) => Some(ColumnTo::LeaveOut),
        Some(BridgeColumnTo::New) => Some(ColumnTo::New),
        Some(BridgeColumnTo::Field) => Some(ColumnTo::Field(given(&choice.field, "field")?)),
        None => None,
    };
    let table = given(&choice.table, "table")?;
    Ok(ColumnChoice {
        to,
        name: choice.name.clone(),
        kind: choice.kind.map(|kind| FoundKind {
            kind: kind.mirror(),
            several: choice.several,
            format: choice
                .address
                .map_or_else(NumberFormat::default, |address| {
                    NumberFormat::of_address(address.mirror())
                }),
            table,
            unsure: false,
        }),
        turned: choice.turned,
        misfits: choice.misfits.mirror(),
    })
}
