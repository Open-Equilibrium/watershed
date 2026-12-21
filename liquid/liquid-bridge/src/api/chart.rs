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
pub struct BridgeChartSetup {
    pub kind: BridgeChartKind,
    pub table: Option<String>,
    pub page: Option<String>,
    pub block: Option<String>,
    pub source: Option<String>,
    pub group: Option<String>,
    pub value: BridgeChartValue,
    pub field: Option<String>,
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
    pub points: Vec<BridgeChartPoint>,
    pub columns: Vec<super::source::BridgeColumn>,
    pub used_by: Vec<super::workspace::BridgeResource>,
}
