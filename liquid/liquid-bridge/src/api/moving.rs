use super::automation::BridgeWorker;
use super::database::{BridgeAddressKind, BridgeFieldKind};
use super::history::BridgeActor;
use super::replica::LiquidWorkspace;
use crate::given::{each_given, given};
use crate::mirror::Mirror;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeMoveHow {
    Into,
    Add,
    Page,
    LeaveOut,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMovedOption {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFieldMove {
    pub field: String,
    pub how: BridgeMoveHow,
    pub into: Option<String>,
    pub options: Vec<BridgeMovedOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLanding {
    pub field: String,
    pub name: String,
    pub shown: String,
    pub left: String,
    pub lost: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeOfferedField {
    pub name: String,
    pub kind: BridgeFieldKind,
    pub address: Option<BridgeAddressKind>,
    pub shown: String,
    pub filled: i64,
    pub how: BridgeFieldMove,
    pub into: Vec<BridgeLanding>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeOfferedTitle {
    pub name: String,
    pub shown: String,
    pub into: String,
    pub left: String,
    pub lost: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMoveOffer {
    pub name: String,
    pub title: BridgeOfferedTitle,
    pub fields: Vec<BridgeOfferedField>,
    pub linking: i64,
    pub comments: i64,
    pub leaves_area: Option<String>,
    pub enters_area: Option<String>,
    pub workers: Vec<BridgeWorker>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSince {
    Changed,
    PageChanged,
    Deleted,
    MovedOn,
    NoWayBack,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMoveBack {
    pub from: String,
    pub rows: Vec<String>,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMovedSince {
    pub since: BridgeSince,
    pub what: Option<String>,
    pub by: Option<BridgeActor>,
    pub table: String,
    pub back: Option<BridgeMoveBack>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeStaysBehind {
    pub table: Option<String>,
    pub rows: i64,
}

impl LiquidWorkspace {
    pub fn move_offer(
        &self,
        from: String,
        rows: Vec<String>,
        to: String,
    ) -> Result<BridgeMoveOffer, String> {
        let (from, to) = (given(&from, "table")?, given(&to, "table")?);
        let rows = each_given(&rows, "row")?;
        self.ask(|workspace| workspace.move_offer(&from, &rows, &to))
            .map(Mirror::mirror)
    }

    pub fn stays_behind(&self, table: String) -> Result<Vec<BridgeStaysBehind>, String> {
        let table = given(&table, "table")?;
        self.ask(|workspace| workspace.stays_behind(&table))
            .map(Mirror::mirror)
    }

    pub fn proposed_workers(&self, proposal: String) -> Result<Vec<BridgeWorker>, String> {
        let proposal = given(&proposal, "proposal")?;
        self.ask(|workspace| workspace.proposed_workers(&proposal))
            .map(Mirror::mirror)
    }
}
