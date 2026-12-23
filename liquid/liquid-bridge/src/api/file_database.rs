use std::sync::{Mutex, PoisonError};

use liquid_app_runtime::{AppError, DatabaseContents, DatabaseReader, DatabaseRows};
use liquid_core::AppRuntime;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDatabaseTable {
    pub name: String,
    pub rows: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDatabaseContents {
    pub tables: Vec<BridgeDatabaseTable>,
    pub separate_log: bool,
    pub size: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDatabaseRows {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[flutter_rust_bridge::frb(opaque)]
pub struct FileDatabase {
    reader: Mutex<DatabaseReader>,
    contents: DatabaseContents,
    size: usize,
}

impl FileDatabase {
    pub(crate) fn open(runtime: &AppRuntime, file: &[u8]) -> Result<Self, String> {
        let (reader, contents) =
            DatabaseReader::open(&runtime.program, runtime.confinement, file).map_err(message)?;
        Ok(Self {
            reader: Mutex::new(reader),
            contents,
            size: file.len(),
        })
    }

    #[flutter_rust_bridge::frb(sync)]
    pub fn contents(&self) -> BridgeDatabaseContents {
        BridgeDatabaseContents {
            tables: self
                .contents
                .tables
                .iter()
                .map(|table| BridgeDatabaseTable {
                    name: table.name.clone(),
                    rows: table.rows.try_into().unwrap_or(i64::MAX),
                })
                .collect(),
            separate_log: self.contents.separate_log,
            size: self.size as i64,
        }
    }

    pub fn page(&self, table: u32, page: i64) -> Result<BridgeDatabaseRows, String> {
        let page = page
            .try_into()
            .map_err(|_| "This table is unavailable.".to_owned())?;
        let DatabaseRows { columns, rows } = self
            .reader
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .page(table as usize, page)
            .map_err(message)?;
        Ok(BridgeDatabaseRows { columns, rows })
    }
}

fn message(error: AppError) -> String {
    error.message().to_owned()
}
