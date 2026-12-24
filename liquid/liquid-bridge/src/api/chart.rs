use flutter_rust_bridge::frb;

use super::database::{BridgeCell, BridgeFilter, BridgeGroupUnit, BridgeLinkedRow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeChartKind {
    Bar,
    Line,
    Pie,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeChartValue {
    Count,
    Sum,
    Average,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeChartEdge {
    pub day: Option<String>,
    pub field: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeChartAxis {
    pub unit: BridgeGroupUnit,
    pub steps: Vec<String>,
    pub undated: i64,
    pub cut: bool,
    pub even: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeZoneOffset {
    pub from: i64,
    pub seconds: i64,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeChartSetup {
    pub kind: BridgeChartKind,
    pub table: Option<String>,
    pub page: Option<String>,
    pub block: Option<String>,
    pub source: Option<String>,
    pub group: Option<String>,
    pub value: BridgeChartValue,
    pub field: Option<String>,
    #[frb(default = "const []")]
    pub filters: Vec<BridgeFilter>,
    pub unit: Option<BridgeGroupUnit>,
    pub from: Option<BridgeChartEdge>,
    pub to: Option<BridgeChartEdge>,
    #[frb(default = false)]
    pub over_time: bool,
    #[frb(default = false)]
    pub even: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeChartPoint {
    pub label: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeChart {
    pub setup: BridgeChartSetup,
    pub source: Option<String>,
    pub problem: Option<String>,
    pub deleted: Option<String>,
    pub points: Vec<BridgeChartPoint>,
    pub axis: Option<BridgeChartAxis>,
    pub columns: Vec<super::source::BridgeColumn>,
    pub used_by: Vec<super::workspace::BridgeResource>,
    pub drawn_at: Option<BridgeDrawnAt>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeDrawnAt {
    pub days: i64,
    pub last_change: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeRowTurn {
    Added,
    Restored,
    Deleted,
    Changed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeMovedCell {
    pub field: String,
    pub before: BridgeCell,
    pub after: BridgeCell,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeMovedRow {
    pub row: BridgeLinkedRow,
    pub turn: BridgeRowTurn,
    pub before: Option<f64>,
    pub after: Option<f64>,
    pub changes: Vec<BridgeMovedCell>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeChartMoves {
    pub rows: Vec<BridgeMovedRow>,
    pub more: i64,
    pub drawn_at: Option<BridgeDrawnAt>,
}
