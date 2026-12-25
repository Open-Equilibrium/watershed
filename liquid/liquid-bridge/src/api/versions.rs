use super::database::{BridgeCell, BridgeField};
use super::diff_lines::BridgeFileLines;
use super::history::{BridgeActor, BridgeVersion, version_at};
use super::replica::LiquidWorkspace;
use super::section::BridgeMark;
use super::workspace::{BridgeTextStyle, BridgeView};
use crate::given::given;
use crate::mirror::Mirror;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeVersionChange {
    Same,
    Added,
    Removed,
    Changed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePiece {
    pub change: BridgeVersionChange,
    pub text: String,
    pub marks: Vec<BridgeMark>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMovedFrom {
    pub up: bool,
    pub below: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFormulaChange {
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeNamedFormula {
    pub formula: String,
    pub named: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeVersionParagraph {
    pub block: String,
    pub style: BridgeTextStyle,
    pub indent: u8,
    pub pieces: Vec<BridgePiece>,
    pub rewritten: bool,
    pub formulas: Vec<BridgeFormulaChange>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeVersionValue {
    pub cell: BridgeCell,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeVersionCell {
    pub field: BridgeField,
    pub before: BridgeVersionValue,
    pub after: BridgeVersionValue,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeVersionRow {
    pub id: String,
    pub change: BridgeVersionChange,
    pub name: String,
    pub cells: Vec<BridgeVersionCell>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeVersionTable {
    pub rows: Vec<BridgeVersionRow>,
    pub more: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeVersionBlock {
    pub view: BridgeView,
    pub name: String,
    pub files: Vec<BridgeFileLines>,
    pub table: Option<BridgeVersionTable>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeVersionPart {
    pub change: BridgeVersionChange,
    pub moved: Option<BridgeMovedFrom>,
    pub joined: bool,
    pub view: String,
    pub notes: Vec<String>,
    pub paragraph: Option<BridgeVersionParagraph>,
    pub block: Option<BridgeVersionBlock>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeVersionChanges {
    pub before: Option<BridgeVersion>,
    pub deleted: bool,
    pub title: Vec<BridgePiece>,
    pub titled_by: Option<BridgeActor>,
    pub notes: Vec<String>,
    pub fields: Vec<BridgeVersionCell>,
    pub parts: Vec<BridgeVersionPart>,
    pub unchanged: Option<String>,
    pub named: Vec<BridgeNamedFormula>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeEarlierKind {
    Shown,
    Deleted,
    NotKept,
    Outside,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeEarlierResult {
    pub kind: BridgeEarlierKind,
    pub text: String,
}

impl LiquidWorkspace {
    pub fn version_changes(
        &self,
        page: String,
        to: String,
    ) -> Result<BridgeVersionChanges, String> {
        let (page, to) = version_at(&page, &to)?;
        self.ask(|workspace| workspace.version_changes(&page, &to))
            .map(Mirror::mirror)
    }

    pub fn version_rows(
        &self,
        page: String,
        to: String,
        table: String,
    ) -> Result<Vec<BridgeVersionRow>, String> {
        let (page, to) = version_at(&page, &to)?;
        let table = given(&table, "table")?;
        self.ask(|workspace| workspace.version_rows(&page, &to, &table))
            .map(Mirror::mirror)
    }

    pub fn earlier_result(
        &self,
        page: String,
        to: String,
        formula: String,
    ) -> Result<BridgeEarlierResult, String> {
        let (page, to) = version_at(&page, &to)?;
        self.ask(|workspace| workspace.earlier_result(&page, &to, &formula))
            .map(Mirror::mirror)
    }

    pub fn preview(&self, page: String, to: String) -> Result<LiquidWorkspace, String> {
        let (page, to) = version_at(&page, &to)?;
        let documents = self.ask(|workspace| workspace.version_documents(&page, &to))?;
        LiquidWorkspace::version(documents)
    }
}
