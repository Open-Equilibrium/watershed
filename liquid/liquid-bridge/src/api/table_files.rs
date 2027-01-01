use flutter_rust_bridge::frb;
use liquid_core::{FieldKind, ImportMisfit, ImportProgress, Origin, Permission, TableImport};

use super::cells::{BridgeCellRange, BridgePasteMisfit, BridgeRegion};
use super::replica::LiquidWorkspace;
use super::workspace::BridgeApplied;
use crate::beside::if_large;
use crate::given::given;
use crate::import::table_files;
use crate::mirror::Mirror;
use crate::state::Inner;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeImportPlace {
    pub area: Option<String>,
    pub parent: Option<String>,
    pub page: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeColumnTo {
    LeaveOut,
    New,
    Field,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeImported {
    pub applied: Option<BridgeApplied>,
    pub tables: Vec<BridgeImportedTable>,
    pub sheets: Vec<BridgeSheetCheck>,
    pub fits: bool,
    pub automations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSheetCheck {
    pub file: String,
    pub total: i64,
    pub rows: i64,
    pub named: bool,
    pub separator: Option<String>,
    pub others: Vec<String>,
    pub unclosed: Option<i64>,
    pub into: Option<String>,
    pub unmatched: bool,
    pub columns: Vec<BridgeColumnCheck>,
    pub added: i64,
    pub changed: i64,
    pub same: i64,
    pub unknown: i64,
    pub unknowns: Vec<String>,
    pub doubled: i64,
    pub doubles: Vec<String>,
    pub left: i64,
    pub twice: Vec<String>,
    pub several: Vec<String>,
    pub clashes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeColumnCheck {
    pub name: String,
    pub filled: i64,
    pub alike: i64,
    pub cut: bool,
    pub to: BridgeColumnTo,
    pub field: String,
    pub kind: FieldKind,
    pub unsure: bool,
    pub options: Vec<String>,
    pub day_first: bool,
    pub decimal: String,
    pub errors: i64,
    pub times: i64,
    pub misfit: Option<BridgeColumnMisfit>,
    pub fills_itself: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeColumnMisfit {
    pub problem: BridgePasteMisfit,
    pub table: Option<String>,
    pub count: i64,
    pub examples: Vec<String>,
    pub as_text: Option<String>,
    pub answer: ImportMisfit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeImportedTable {
    pub table: String,
    pub name: String,
    pub added: i64,
    pub changed: i64,
    pub values: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeImportProgress {
    pub done: i64,
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeNamedRange {
    pub range: BridgeCellRange,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTableExport {
    pub bytes: Vec<u8>,
    pub rows: i64,
    pub fields: i64,
    pub pages: i64,
    pub files: i64,
    pub other_zones: i64,
}

#[frb(opaque)]
pub struct BridgeTableImport {
    import: TableImport,
    progress: ImportProgress,
}

pub fn read_table_files(paths: Vec<String>) -> Result<BridgeTableImport, String> {
    Ok(BridgeTableImport {
        import: table_files(&paths)?,
        progress: ImportProgress::default(),
    })
}

impl BridgeTableImport {
    #[frb(sync)]
    pub fn progress(&self) -> BridgeImportProgress {
        let (done, total) = self.progress.rows();
        BridgeImportProgress {
            done: done.mirror(),
            total: total.mirror(),
        }
    }

    #[frb(sync)]
    pub fn cancel(&self) {
        self.progress.cancel();
    }
}

impl LiquidWorkspace {
    pub fn import_tables(
        &self,
        files: &BridgeTableImport,
        place: Option<BridgeImportPlace>,
        into: Option<String>,
        region: BridgeRegion,
    ) -> Result<BridgeImported, String> {
        let place = place.map(|place| place.to_core()).transpose()?;
        let choices = files.import.by_name(given(&into, "table")?);
        let region = region.mirror();
        self.large_with(
            if_large(files.import.rows()).map(|_| files.progress.clone()),
            |workspace, owner| {
                let imported = workspace.import_tables(
                    (owner.clone(), Origin::Ui),
                    &files.import,
                    (place.as_ref(), &choices),
                    &region,
                    Some(&files.progress),
                )?;
                Ok((imported.applied.clone(), imported.mirror()))
            },
        )
    }

    pub fn whole_table(&self, table: String) -> Result<BridgeNamedRange, String> {
        let table = given(&table, "table")?;
        let (range, names) = self.ask(|workspace| workspace.whole_table(&table))?;
        Ok(BridgeNamedRange {
            range: range.mirror(),
            names,
        })
    }

    pub fn export_cells(
        &self,
        range: BridgeCellRange,
        names: Vec<String>,
        preview: bool,
        sheet: Option<String>,
    ) -> Result<BridgeTableExport, String> {
        let range = range.to_core()?;
        let format = match sheet {
            _ if preview => liquid_core::ExportFormat::Preview,
            Some(name) => liquid_core::ExportFormat::Excel(name),
            None => liquid_core::ExportFormat::Csv,
        };
        let read = |state: &mut Inner, part: &liquid_core::CellRange| {
            let read = state.workspace.export_part(&Permission::Owner, part);
            read.map_err(crate::message::message)
        };
        for _ in 0..3 {
            let watch = self
                .state()?
                .workspace
                .storage()
                .disk()
                .map_err(crate::message::message)?
                .watch();
            let mut changed = false;
            let done = liquid_core::export_table(range.clone(), &names, format.clone(), |part| {
                let mut state = self.state()?;
                changed = watch.overlaps(&Default::default(), true);
                if changed {
                    return Err(String::new());
                }
                read(&mut state, part)
            });
            if !changed {
                return done.map(exported);
            }
        }
        let mut state = self.state()?;
        let export =
            liquid_core::export_table(range, &names, format, |part| read(&mut state, part));
        export.map(exported)
    }
}

fn exported((export, workbook): (liquid_core::TableExport, Option<Vec<u8>>)) -> BridgeTableExport {
    let mut result: BridgeTableExport = export.mirror();
    if let Some(bytes) = workbook {
        result.bytes = bytes;
    }
    result
}
