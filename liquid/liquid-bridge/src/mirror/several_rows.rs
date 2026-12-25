use liquid_core::{
    AgentsAgreed, AgentsAsked, Cell, HeldInField, HeldInRows, HeldPart, RowId, RowsEdit, Worker,
};

use super::database::linked;
use super::mirrors;
use crate::api::database::BridgeRegroup;
use crate::api::several_rows::{
    BridgeAgentsAgreed, BridgeAgentsAsked, BridgeHeldInField, BridgeHeldInRows, BridgeHeldPart,
    BridgeRowWorker, BridgeRowsEdit,
};
use crate::given::{each, each_given, given, place, units};

mirrors! {
    (asked: AgentsAsked) -> BridgeAgentsAsked { automation, name, to, rows, titles }
    (part: HeldPart) -> BridgeHeldPart { id, rows, linked }
    (held: HeldInField) -> BridgeHeldInField {
        same: held.same.map(|same| match same {
            Cell::Links(_) => {
                let named: Vec<_> = held.parts.iter().filter_map(|part| part.linked.clone()).collect();
                linked(same, &named)
            }
            same => same.mirror(),
        }),
        field, values, parts,
    }
    (held: HeldInRows) -> BridgeHeldInRows { rows, pages, withheld, workers, fields }
    (on: (RowId, Worker)) -> BridgeRowWorker { row: on.0.mirror(), worker: on.1.mirror() }
}

impl BridgeRowsEdit {
    pub(crate) fn to_core(&self) -> Result<RowsEdit, String> {
        Ok(RowsEdit {
            table: given(&self.table, "table")?,
            rows: each(&self.rows, |change| {
                let rows = each_given(&change.rows, "row")?;
                Ok((rows, each(&change.changes, BridgeRegroup::to_core)?))
            })?,
            carried: self.carried,
            place: self.placed.then(|| place(false, &self.after)).transpose()?,
        })
    }
}

impl BridgeAgentsAgreed {
    pub(crate) fn to_core(&self) -> Result<AgentsAgreed, String> {
        Ok(AgentsAgreed {
            automation: given(&self.automation, "automation")?,
            rows: each_given(&self.rows, "row")?,
            confirmed: units(self.confirmed, "confirmed")?,
        })
    }
}
