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
    bytes: Vec<u8>,
    separator: Option<char>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, Serialize)]
pub enum ImportPlace {
    Area {
        area: AreaId,
        #[serde(default)]
        parent: Option<PageId>,
    },
    Page {
        page: PageId,
        #[serde(default)]
        after: Option<ViewId>,
    },
}

#[derive(Clone, Debug, Default)]
pub struct ImportChoices {
    pub sheets: Vec<SheetChoices>,
    pub starts: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SheetChoices {
    pub skip: bool,
    pub separator: Option<char>,
    pub named: Option<bool>,
    pub into: Option<BlockId>,
    pub same: Option<SameRows>,
    pub columns: Vec<ColumnChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SameRows {
    AddAll,
    By(FieldId),
}

#[derive(Clone, Debug, Default)]
pub struct ColumnChoice {
    pub to: Option<ColumnTo>,
    pub name: Option<String>,
    pub kind: Option<FoundKind>,
    pub turned: bool,
    pub misfits: Option<ImportMisfit>,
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
    pub digest: String,
    pub sheets: Vec<SheetCheck>,
    pub rows: usize,
    pub fits: bool,
    pub automations: Vec<WouldStart>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WouldStart {
    pub name: String,
    pub rows: usize,
    pub at_most: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SheetCheck {
    pub name: String,
    pub file: String,
    pub total: usize,
    pub rows: usize,
    pub skip: bool,
    pub named: bool,
    pub separator: Option<char>,
    pub others: Vec<char>,
    pub into: Option<BlockId>,
    pub id: String,
    pub table: String,
    pub columns: Vec<ColumnCheck>,
    pub same_by: Option<FieldId>,
    pub new: usize,
    pub changed: usize,
    pub same: usize,
    pub unnamed: usize,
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
pub enum Imported {
    Changed(Box<ImportCheck>),
    Done {
        applied: Applied,
        tables: Vec<ImportedTable>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportedTable {
    pub table: BlockId,
    pub name: String,
    pub added: usize,
    pub changed: usize,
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

    pub(crate) fn goes_on(&self) -> Result<(), Error> {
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
    pub fn of(files: Vec<ImportedFile>) -> Result<Self, Error> {
        let mut sheets = Vec::with_capacity(files.len());
        for ImportedFile { name, bytes } in files {
            if bytes.len() as u64 > MAX_SOURCE_FILE {
                return Err(Error::TooLarge);
            }
            sheets.push(Sheet {
                name: plain_name(&name),
                file: name,
                table: BlockId::new()?,
                rows: Vec::new(),
                fields: Vec::new(),
                read: read_csv(&bytes, None, MAX_IMPORTED_ROWS + 1),
                bytes,
                separator: None,
            });
        }
        Ok(Self { sheets })
    }

    pub(crate) fn fits(&self, choices: &ImportChoices) -> bool {
        let sheets = self.sheets.iter().enumerate();
        let taken = sheets.filter(|(at, _)| !choices.sheet(*at).is_some_and(|it| it.skip));
        let (mut rows, mut cells) = (0, 0);
        for (_, sheet) in taken {
            let width = sheet.read.rows.first().map_or(0, Vec::len);
            if width > MAX_FIELDS {
                return false;
            }
            rows += sheet.read.total.saturating_sub(1);
            cells += sheet.read.total.saturating_sub(1) * width;
        }
        rows <= MAX_IMPORTED_ROWS && cells <= MAX_IMPORTED_CELLS
    }
}

impl ImportChoices {
    pub(crate) fn sheet(&self, at: usize) -> Option<&SheetChoices> {
        self.sheets.get(at)
    }
}

impl Sheet {
    pub(crate) fn follow(&mut self, separator: Option<char>) -> Result<(), Error> {
        if separator != self.separator {
            self.read = read_csv(&self.bytes, separator, MAX_IMPORTED_ROWS + 1);
            self.separator = separator;
        }
        while self.rows.len() < self.read.rows.len() {
            self.rows.push(RowId::new()?);
        }
        let width = self.read.rows.first().map_or(0, Vec::len).min(MAX_FIELDS);
        while self.fields.len() < width {
            self.fields.push([FieldId::new()?, FieldId::new()?]);
        }
        Ok(())
    }
}
