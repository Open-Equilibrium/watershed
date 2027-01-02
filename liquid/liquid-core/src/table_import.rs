use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde::Serialize;

use crate::csv_file::{CsvFile, MAX_IMPORTED_CELLS, MAX_IMPORTED_ROWS, read_csv};
use crate::{
    Applied, AreaId, BlockId, Error, FieldId, FieldKind, FoundKind, MAX_FIELDS, MAX_SOURCE_FILE,
    PageId, PasteMisfit, RowId, ViewId,
};

#[derive(Clone, Debug)]
pub struct ImportedFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

pub struct TableImport {
    pub(crate) sheets: Vec<Sheet>,
}

pub(crate) struct Sheet {
    pub(crate) name: String,
    pub(crate) file: String,
    pub(crate) table: BlockId,
    pub(crate) rows: Vec<RowId>,
    pub(crate) fields: Vec<[FieldId; 2]>,
    pub(crate) read: CsvFile,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, Serialize)]
pub enum ImportPlace {
    Area {
        area: AreaId,
        parent: Option<PageId>,
    },
    Page {
        page: PageId,
        after: Option<ViewId>,
    },
}

#[derive(Clone, Debug, Default)]
pub struct ImportChoices {
    pub sheets: Vec<SheetChoices>,
    pub by_name: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SheetChoices {
    pub into: Option<BlockId>,
    pub same: Option<SameRows>,
    pub columns: Vec<Option<ColumnTo>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SameRows {
    AddAll,
    ById,
    By(FieldId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum ColumnTo {
    LeaveOut,
    New,
    Field(FieldId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ImportMisfit {
    AsText,
    Empty,
    AddRows,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ImportCheck {
    pub sheets: Vec<SheetCheck>,
    pub fits: bool,
    pub automations: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SheetCheck {
    pub name: String,
    pub file: String,
    pub total: usize,
    pub rows: usize,
    pub named: bool,
    pub separator: Option<char>,
    pub others: Vec<char>,
    pub unclosed: Option<usize>,
    pub into: Option<BlockId>,
    pub unmatched: bool,
    pub table: String,
    pub columns: Vec<ColumnCheck>,
    pub same_by: Option<FieldId>,
    pub new: usize,
    pub changed: usize,
    pub same: usize,
    pub unnamed: usize,
    pub unknown: usize,
    pub unknowns: Vec<String>,
    pub doubled: usize,
    pub doubles: Vec<String>,
    pub left: usize,
    pub twice: Vec<String>,
    pub several: Vec<String>,
    pub clashes: Vec<String>,
    pub changes: Vec<ImportedChange>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ColumnCheck {
    pub name: String,
    pub samples: Vec<String>,
    pub filled: usize,
    pub alike: usize,
    pub cut: bool,
    pub to: ColumnTo,
    pub field: String,
    pub kind: FoundKind,
    pub linked: Option<String>,
    pub options: Vec<String>,
    pub day_first: bool,
    pub decimal: char,
    pub errors: usize,
    pub times: usize,
    pub misfit: Option<ColumnMisfit>,
    pub fills_itself: Option<FieldId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ColumnMisfit {
    pub problem: PasteMisfit,
    pub count: usize,
    pub examples: Vec<String>,
    pub as_text: Option<String>,
    pub answer: ImportMisfit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportedChange {
    pub row: String,
    pub cells: Vec<ImportedCell>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportedCell {
    pub field: String,
    pub kind: FieldKind,
    pub old: String,
    pub new: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    pub check: ImportCheck,
    pub applied: Option<Applied>,
    pub tables: Vec<ImportedTable>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportedTable {
    pub table: BlockId,
    pub name: String,
    pub added: usize,
    pub changed: usize,
    pub values: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ImportProgress(Arc<Progress>);

#[derive(Debug, Default)]
struct Progress {
    done: AtomicUsize,
    total: AtomicUsize,
    canceled: AtomicBool,
}

impl ImportProgress {
    pub fn cancel(&self) {
        self.0.canceled.store(true, Ordering::Relaxed);
    }

    pub fn rows(&self) -> (usize, usize) {
        let total = self.0.total.load(Ordering::Relaxed);
        (self.0.done.load(Ordering::Relaxed).min(total), total)
    }

    pub(crate) fn starts(&self, total: usize) {
        self.0.total.store(total, Ordering::Relaxed);
    }

    pub(crate) fn step(&self) -> Result<(), Error> {
        self.0.done.fetch_add(1, Ordering::Relaxed);
        self.goes_on()
    }

    pub fn goes_on(&self) -> Result<(), Error> {
        match self.0.canceled.load(Ordering::Relaxed) {
            true => Err(Error::Canceled),
            false => Ok(()),
        }
    }
}

fn plain_name(file: &str) -> String {
    let name = file.rsplit_once('.').map_or(file, |(name, _)| name).trim();
    if name.is_empty() { file } else { name }.to_owned()
}

impl TableImport {
    pub fn rows(&self) -> usize {
        self.sheets
            .iter()
            .map(|s| s.read.total.saturating_sub(1))
            .sum()
    }

    pub fn of(files: Vec<ImportedFile>) -> Result<Self, Error> {
        let mut sheets = Vec::with_capacity(files.len());
        for ImportedFile { name, bytes } in files {
            if bytes.len() as u64 > MAX_SOURCE_FILE {
                return Err(Error::TooLarge);
            }
            let read = read_csv(&bytes, None, MAX_IMPORTED_ROWS + 1);
            let width = read.rows.first().map_or(0, Vec::len).min(MAX_FIELDS);
            let fields = (0..width).map(|_| Ok([FieldId::new()?, FieldId::new()?]));
            sheets.push(Sheet {
                name: plain_name(&name),
                file: name,
                table: BlockId::new()?,
                rows: (read.rows.iter().map(|_| RowId::new())).collect::<Result<_, _>>()?,
                fields: fields.collect::<Result<_, Error>>()?,
                read,
            });
        }
        Ok(Self { sheets })
    }

    #[must_use]
    pub fn by_name(&self, into: Option<BlockId>) -> ImportChoices {
        let sheet = SheetChoices {
            into,
            same: Some(SameRows::ById),
            ..SheetChoices::default()
        };
        ImportChoices {
            sheets: vec![sheet; self.sheets.len()],
            by_name: true,
        }
    }

    pub(crate) fn fits(&self) -> bool {
        let (mut rows, mut cells) = (0, 0);
        for sheet in &self.sheets {
            let width = sheet.read.rows.first().map_or(0, Vec::len);
            if width > MAX_FIELDS || sheet.read.total > sheet.read.rows.len() {
                return false;
            }
            rows += sheet.read.total.saturating_sub(1);
            cells += sheet.read.total.saturating_sub(1) * width;
        }
        rows <= MAX_IMPORTED_ROWS && cells <= MAX_IMPORTED_CELLS
    }
}
