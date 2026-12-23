use flutter_rust_bridge::frb;

use super::database::{BridgeCell, BridgeFilter};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeTriggerKind {
    RowAdded,
    FieldChanged,
    Clicked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTrigger {
    pub kind: BridgeTriggerKind,
    pub table: String,
    pub field: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeStepKind {
    Set,
    Change,
    AddRow,
    CreatePage,
    Notify,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeStepCell {
    pub field: String,
    pub value: Option<BridgeCell>,
    pub from: Option<String>,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeStep {
    pub kind: BridgeStepKind,
    pub field: Option<String>,
    pub value: Option<BridgeCell>,
    pub remove: Option<BridgeCell>,
    pub table: Option<String>,
    pub cells: Vec<BridgeStepCell>,
    pub message: Option<String>,
    pub template: Option<String>,
    pub area: Option<String>,
    pub parent: Option<String>,
    #[frb(default = false)]
    pub row: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeAutomationSetup {
    pub name: String,
    pub trigger: Option<BridgeTrigger>,
    pub conditions: Vec<BridgeFilter>,
    pub steps: Vec<BridgeStep>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeAttentionKind {
    TableDeleted,
    FieldRemoved,
    OptionRemoved,
    TemplateDeleted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAttention {
    pub kind: BridgeAttentionKind,
    pub table: String,
    pub field: Option<String>,
    pub option: Option<String>,
    pub page: Option<String>,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLastRun {
    pub at: i64,
    pub set: i64,
    pub added: i64,
    pub pages: i64,
    pub notified: i64,
    #[frb(default = 0)]
    pub kept: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeWorkspaceAutomation {
    pub id: String,
    pub setup: BridgeAutomationSetup,
    pub on: bool,
    pub attention: Option<BridgeAttention>,
    pub last: Option<BridgeLastRun>,
    pub owner: Option<String>,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRan {
    pub automation: String,
    pub name: String,
    pub notices: Vec<String>,
    pub failure: Option<String>,
}
