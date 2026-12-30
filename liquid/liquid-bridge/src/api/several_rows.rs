use liquid_core::{AgentsAnswer, BlockId, Origin, RowsDeed};

use super::automation::{BridgeAssign, BridgeRan, BridgeWorker};
use super::database::{BridgeCell, BridgeFilter, BridgeLinkedRow, BridgeRegroup};
use super::moving::BridgeFieldMove;
use super::replica::LiquidWorkspace;
use super::workspace::{BridgeApplied, BridgeDependent, BridgeQuery};
use crate::answers::Asked;
use crate::given::{each, each_given, given};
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
pub struct BridgeRowsMove {
    pub table: String,
    pub rows: Vec<String>,
    pub to: String,
    pub moves: Vec<BridgeFieldMove>,
    pub apart: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeGroupsShown {
    pub shown: Vec<BridgeFilter>,
    pub hidden: Vec<BridgeFilter>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeRowsShown {
    pub query: BridgeQuery,
    pub groups: Vec<BridgeGroupsShown>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAskedBy {
    pub automation: String,
    pub name: String,
    pub to: BridgeAssign,
    pub rows: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeNamedStart {
    pub automation: String,
    pub setup: String,
    pub row: String,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAgentsAsked {
    pub starts: Vec<BridgeNamedStart>,
    pub by: Vec<BridgeAskedBy>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAgentsAnswer {
    pub ask_above: i64,
    pub agreed: Option<Vec<BridgeNamedStart>>,
    pub confirmed: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeRowsDone {
    pub applied: Option<BridgeApplied>,
    pub ran: Vec<BridgeRan>,
    pub ran_on: i64,
    pub left_out: i64,
    pub asked: Option<BridgeAgentsAsked>,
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

    pub fn rows_shown(&self, shown: BridgeRowsShown) -> Result<Vec<String>, String> {
        let mut inner = self.state()?;
        let rows = Asked::new(&shown.query).and_then(|asked| {
            let (table, shown) = asked.rows_shown(&mut inner.workspace, &shown)?;
            let rows = inner
                .workspace
                .on_one_day(|workspace| workspace.rows_in_view(&table, &shown));
            rows.map(Mirror::mirror).map_err(message)
        });
        inner.release_unfollowed();
        rows
    }

    pub fn edit_rows(
        &self,
        edit: BridgeRowsEdit,
        shown: BridgeRowsShown,
        agents: BridgeAgentsAnswer,
    ) -> Result<BridgeRowsDone, String> {
        self.change_rows(
            RowsDeed::Edit(edit.to_core()?),
            &shown,
            &agents.to_core()?,
            vec![],
        )
    }

    pub fn press_rows(
        &self,
        press: BridgeRowsPress,
        shown: BridgeRowsShown,
        agents: BridgeAgentsAnswer,
    ) -> Result<BridgeRowsDone, String> {
        let deed = RowsDeed::Press {
            table: given(&press.table, "table")?,
            rows: each_given(&press.rows, "row")?,
            field: given(&press.field, "field")?,
        };
        self.change_rows(deed, &shown, &agents.to_core()?, vec![])
    }

    pub fn remove_picked(
        &self,
        table: String,
        rows: Vec<String>,
        shown: BridgeRowsShown,
        expected: Vec<BridgeDependent>,
    ) -> Result<BridgeRowsDone, String> {
        let deed = RowsDeed::Remove {
            table: given(&table, "table")?,
            rows: each_given(&rows, "row")?,
        };
        self.change_rows(deed, &shown, &AgentsAnswer::default(), expected)
    }

    pub fn move_picked(
        &self,
        moved: BridgeRowsMove,
        shown: BridgeRowsShown,
        agents: BridgeAgentsAnswer,
    ) -> Result<BridgeRowsDone, String> {
        let deed = RowsDeed::Move {
            table: given(&moved.table, "table")?,
            rows: each_given(&moved.rows, "row")?,
            to: given(&moved.to, "table")?,
            fields: each(&moved.moves, BridgeFieldMove::to_core)?,
            apart: moved.apart,
        };
        self.change_rows(deed, &shown, &agents.to_core()?, vec![])
    }

    fn change_rows(
        &self,
        deed: RowsDeed,
        shown: &BridgeRowsShown,
        agents: &AgentsAnswer,
        expected: Vec<BridgeDependent>,
    ) -> Result<BridgeRowsDone, String> {
        let asked = Asked::new(&shown.query)?;
        let mut inner = self.writable().map_err(message)?;
        let owner = inner.owner();
        let (_, shown) = asked.rows_shown(&mut inner.workspace, shown)?;
        let workspace = &mut inner.workspace;
        if let RowsDeed::Remove { table, rows } = &deed {
            let range = liquid_core::CellRange {
                tables: vec![liquid_core::RangeTable {
                    table: table.clone(),
                    fields: vec![],
                }],
                rows: rows
                    .iter()
                    .map(|row| liquid_core::RangeRow {
                        table: 0,
                        row: row.clone(),
                    })
                    .collect(),
            };
            super::cells::check_rows(workspace, &range, &expected).map_err(message)?;
        }
        let done = workspace.change_together(&owner, Origin::Ui, deed, &shown, agents);
        inner.settle(done).map(Mirror::mirror).map_err(message)
    }
}
