use std::sync::{Mutex, PoisonError};

use flutter_rust_bridge::frb;
use liquid_core::{ImportProgress, Imported, Origin, Permission, TableImport};

use super::cells::{BridgeCellRange, BridgePasteMisfit, BridgeRegion};
use super::database::{BridgeAddressKind, BridgeFieldKind, BridgeNumberFormat};
use super::replica::LiquidWorkspace;
use super::workspace::BridgeApplied;
use crate::given::given;
use crate::import::table_files;
use crate::mirror::Mirror;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeImportPlace {
    pub area: Option<String>,
    pub parent: Option<String>,
    pub page: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeImportChoices {
    pub sheets: Vec<BridgeSheetChoices>,
    pub starts: bool,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSheetChoices {
    #[frb(default = false)]
    pub skip: bool,
    pub separator: Option<String>,
    pub named: Option<bool>,
    pub into: Option<String>,
    #[frb(default = false)]
    pub add_all: bool,
    pub same_by: Option<String>,
    #[frb(default = "const []")]
    pub columns: Vec<BridgeColumnChoice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeColumnTo {
    LeaveOut,
    New,
    Field,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeImportMisfit {
    AsText,
    Empty,
    AddRows,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeColumnChoice {
    pub to: Option<BridgeColumnTo>,
    pub field: Option<String>,
    pub name: Option<String>,
    pub kind: Option<BridgeFieldKind>,
    pub address: Option<BridgeAddressKind>,
    #[frb(default = false)]
    pub several: bool,
    pub table: Option<String>,
    #[frb(default = false)]
    pub turned: bool,
    pub misfits: Option<BridgeImportMisfit>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeImportCheck {
    pub digest: String,
    pub sheets: Vec<BridgeSheetCheck>,
    pub rows: i64,
    pub fits: bool,
    pub automations: Vec<BridgeWouldStart>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWouldStart {
    pub name: String,
    pub rows: i64,
    pub at_most: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSheetCheck {
    pub name: String,
    pub file: String,
    pub total: i64,
    pub rows: i64,
    pub skip: bool,
    pub named: bool,
    pub separator: Option<String>,
    pub others: Vec<String>,
    pub into: Option<String>,
    pub id: String,
    pub table: String,
    pub columns: Vec<BridgeColumnCheck>,
    pub same_by: Option<String>,
    pub added: i64,
    pub changed: i64,
    pub same: i64,
    pub unnamed: i64,
    pub left: i64,
    pub twice: Vec<String>,
    pub several: Vec<String>,
    pub clashes: Vec<String>,
    pub changes: Vec<BridgeImportedChange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeColumnCheck {
    pub name: String,
    pub samples: Vec<String>,
    pub to: BridgeColumnTo,
    pub into: Option<String>,
    pub field: String,
    pub kind: BridgeFieldKind,
    pub address: Option<BridgeAddressKind>,
    pub several: bool,
    pub format: Option<BridgeNumberFormat>,
    pub table: Option<String>,
    pub linked: Option<String>,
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
    pub may_add: bool,
    pub count: i64,
    pub examples: Vec<String>,
    pub as_text: Option<String>,
    pub answer: BridgeImportMisfit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeImportedChange {
    pub row: String,
    pub cells: Vec<BridgeImportedCell>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeImportedCell {
    pub field: String,
    pub kind: BridgeFieldKind,
    pub old: String,
    pub new_value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeImportedTables {
    pub changed: Option<BridgeImportCheck>,
    pub applied: Option<BridgeApplied>,
    pub tables: Vec<BridgeImportedTable>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeImportedTable {
    pub table: String,
    pub name: String,
    pub added: i64,
    pub changed: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeImportProgress {
    pub done: i64,
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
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
}

#[frb(opaque)]
pub struct BridgeTableImport {
    import: Mutex<TableImport>,
    progress: ImportProgress,
}

pub fn read_table_files(paths: Vec<String>) -> Result<BridgeTableImport, String> {
    Ok(BridgeTableImport {
        import: Mutex::new(table_files(&paths)?),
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
    pub fn check_import(
        &self,
        files: &BridgeTableImport,
        place: Option<BridgeImportPlace>,
        choices: BridgeImportChoices,
        region: BridgeRegion,
    ) -> Result<BridgeImportCheck, String> {
        let place = place.map(|place| place.to_core()).transpose()?;
        let (choices, region) = (choices.to_core()?, region.mirror());
        let mut import = files.import.lock().unwrap_or_else(PoisonError::into_inner);
        self.ask(|w| w.check_import(&mut import, place.as_ref(), &choices, &region))
            .map(Mirror::mirror)
    }

    pub fn import_tables(
        &self,
        files: &BridgeTableImport,
        place: Option<BridgeImportPlace>,
        choices: BridgeImportChoices,
        region: BridgeRegion,
        checked: String,
    ) -> Result<BridgeImportedTables, String> {
        let place = place.map(|place| place.to_core()).transpose()?;
        let (choices, region) = (choices.to_core()?, region.mirror());
        let mut import = files.import.lock().unwrap_or_else(PoisonError::into_inner);
        self.change_with(|workspace, owner| {
            let imported = workspace.import_tables(
                (owner.clone(), Origin::Ui),
                &mut import,
                (place.as_ref(), &choices),
                (&region, &checked),
                Some(&files.progress),
            )?;
            let applied = match &imported {
                Imported::Done { applied, .. } => Some(applied.clone()),
                Imported::Changed(_) => None,
            };
            Ok((applied, imported.mirror()))
        })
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
    ) -> Result<BridgeTableExport, String> {
        let range = range.to_core()?;
        self.ask(|workspace| workspace.export_cells(&Permission::Owner, &range, &names))
            .map(Mirror::mirror)
    }
}
