use liquid_core::{BlockId, Origin};

use super::automation::{BridgeAssign, BridgeRan, BridgeWorker};
use super::database::{BridgeCell, BridgeLinkedRow, BridgeRegroup};
use super::replica::LiquidWorkspace;
use super::workspace::BridgeApplied;
use crate::given::{each_given, given};
use crate::message::message;
use crate::mirror::Mirror;

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeRowsChange {
    pub rows: Vec<String>,
    pub changes: Vec<BridgeRegroup>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeRowsEdit {
    pub table: String,
    pub rows: Vec<BridgeRowsChange>,
    pub placed: bool,
    pub after: Option<String>,
    pub carried: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRowsPress {
    pub table: String,
    pub rows: Vec<String>,
    pub field: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAgentsAsked {
    pub automation: String,
    pub name: String,
    pub to: BridgeAssign,
    pub rows: Vec<String>,
    pub titles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAgentsAgreed {
    pub automation: String,
    pub rows: Vec<String>,
    pub confirmed: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHeldPart {
    pub id: String,
    pub rows: i64,
    pub linked: Option<BridgeLinkedRow>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeHeldInField {
    pub field: String,
    pub values: i64,
    pub same: Option<BridgeCell>,
    pub parts: Vec<BridgeHeldPart>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRowWorker {
    pub row: String,
    pub worker: BridgeWorker,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeHeldInRows {
    pub rows: Vec<String>,
    pub pages: i64,
    pub withheld: i64,
    pub workers: Vec<BridgeRowWorker>,
    pub fields: Vec<BridgeHeldInField>,
}

impl LiquidWorkspace {
    pub fn held_in_rows(
        &self,
        table: String,
        rows: Vec<String>,
    ) -> Result<BridgeHeldInRows, String> {
        let table: BlockId = given(&table, "table")?;
        let rows = each_given(&rows, "row")?;
        self.ask(|workspace| workspace.held_in_rows(&table, &rows))
            .map(Mirror::mirror)
    }

    pub fn agents_for_edit(&self, edit: BridgeRowsEdit) -> Result<Vec<BridgeAgentsAsked>, String> {
        let deed = liquid_core::RowsDeed::Edit(edit.to_core()?);
        let mut inner = self.writable().map_err(message)?;
        let asked = inner.workspace.agents_started(&deed);
        asked.map(Mirror::mirror).map_err(message)
    }

    pub fn agents_for_press(
        &self,
        press: BridgeRowsPress,
    ) -> Result<Vec<BridgeAgentsAsked>, String> {
        let deed = liquid_core::RowsDeed::Press {
            table: given(&press.table, "table")?,
            rows: each_given(&press.rows, "row")?,
            field: given(&press.field, "field")?,
        };
        let mut inner = self.writable().map_err(message)?;
        let asked = inner.workspace.agents_started(&deed);
        asked.map(Mirror::mirror).map_err(message)
    }

    pub fn edit_rows(
        &self,
        edit: BridgeRowsEdit,
        agreed: Vec<BridgeAgentsAgreed>,
    ) -> Result<BridgeApplied, String> {
        let (edit, agreed) = (edit.to_core()?, agreed_all(&agreed)?);
        self.change(|workspace, owner| {
            workspace.edit_rows(owner.clone(), Origin::Ui, &edit, &agreed)
        })
        .map(Mirror::mirror)
        .map_err(message)
    }

    pub fn press_rows(
        &self,
        press: BridgeRowsPress,
        agreed: Vec<BridgeAgentsAgreed>,
    ) -> Result<Vec<BridgeRan>, String> {
        let (table, field) = (given(&press.table, "table")?, given(&press.field, "field")?);
        let rows = each_given(&press.rows, "row")?;
        let agreed = agreed_all(&agreed)?;
        let mut inner = self.writable().map_err(message)?;
        let owner = inner.owner();
        let ran = inner
            .workspace
            .press_rows(&owner, &table, &rows, &field, &agreed);
        inner.settle(ran).map(Mirror::mirror).map_err(message)
    }
}

fn agreed_all(agreed: &[BridgeAgentsAgreed]) -> Result<Vec<liquid_core::AgentsAgreed>, String> {
    crate::given::each(agreed, BridgeAgentsAgreed::to_core)
}
