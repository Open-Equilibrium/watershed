use liquid_core::{
    AgentsAgreed, AgentsAnswer, AgentsAsked, AskedBy, Cell, HeldInField, HeldInRows, HeldPart,
    NamedStart, RowId, RowsDone, RowsEdit, Worker,
};

use super::database::linked;
use super::mirrors;
use crate::api::database::BridgeRegroup;
use crate::api::several_rows::{
    BridgeAgentsAnswer, BridgeAgentsAsked, BridgeAskedBy, BridgeHeldInField, BridgeHeldInRows,
    BridgeHeldPart, BridgeNamedStart, BridgeRowWorker, BridgeRowsDone, BridgeRowsEdit,
};
use crate::given::{each, each_given, given, place, units};

mirrors! {
    (by: AskedBy) -> BridgeAskedBy { automation, name, to, rows }
    (named: NamedStart) -> BridgeNamedStart { automation, setup, row, title }
    (asked: AgentsAsked) -> BridgeAgentsAsked { starts, by }
    (done: RowsDone) -> BridgeRowsDone { applied, ran, ran_on, left_out, asked }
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

impl BridgeAgentsAnswer {
    pub(crate) fn to_core(&self) -> Result<AgentsAnswer, String> {
        let agreed = self.agreed.as_ref().map(|named| {
            Ok::<_, String>(AgentsAgreed {
                starts: each(named, |named| {
                    Ok(NamedStart {
                        automation: given(&named.automation, "Automation")?,
                        setup: named.setup.clone(),
                        row: given(&named.row, "row")?,
                        title: named.title.clone(),
                    })
                })?,
                confirmed: units(self.confirmed, "confirmed")?,
            })
        });
        Ok(AgentsAnswer {
            ask_above: units(self.ask_above, "ask above")?,
            agreed: agreed.transpose()?,
        })
    }
}
