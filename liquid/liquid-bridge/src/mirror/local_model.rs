use liquid_core::{AskState, HeldRow, Misfit, ModelInfo, ModelState, OpenRow, OutsideState};
use liquid_core::{Progress, RowsWaiting, TrialCount, Waiting};

use super::{Mirror, mirrors};
use crate::api::database::BridgeFieldCell;
use crate::api::local_model::{
    BridgeHeldRow, BridgeLocalModel, BridgeMisfit, BridgeModelStage as Stage, BridgeOpenRow,
    BridgeRowsWaiting, BridgeTrialCount, BridgeWaiting,
};

mirrors! {
    (waiting: Waiting) -> BridgeWaiting {
        id, automation, name, table, row, title,
        confirmed: waiting.state != AskState::Unconfirmed,
        failed: match waiting.state {
            AskState::Failed(reason) => Some(reason),
            _ => None,
        },
    }
    (waiting: RowsWaiting) -> BridgeRowsWaiting { computer, rows }
    (row: OpenRow) -> BridgeOpenRow { automation, table, row, needs }
    (count: TrialCount) -> BridgeTrialCount { filled, wrong }
    (out: Misfit) -> BridgeMisfit { field, name, text }
    (held: HeldRow) -> BridgeHeldRow {
        row, at, readable,
        checked: held.state == OutsideState::Held,
        harmless: held.state == OutsideState::Unfit,
        left_out,
        cells: held
            .cells
            .into_iter()
            .map(|(field, value)| BridgeFieldCell {
                field: field.mirror(),
                value: value.mirror(),
            })
            .collect(),
    }
}

impl Mirror<BridgeLocalModel> for (ModelInfo, ModelState) {
    fn mirror(self) -> BridgeLocalModel {
        let (info, state) = self;
        let none = Progress {
            loaded: 0,
            total: info.bytes,
            seconds_left: None,
        };
        let (stage, progress, (needs, has)) = match state {
            ModelState::TooLittleMemory { needs, has } => {
                (Stage::TooLittleMemory, none, (needs, has))
            }
            ModelState::NoGraphics => (Stage::NoGraphics, none, (0, 0)),
            ModelState::Missing => (Stage::Missing, none, (0, 0)),
            ModelState::Loading(progress) => (Stage::Loading, progress, (0, 0)),
            ModelState::Paused(progress) => (Stage::Paused, progress, (0, 0)),
            ModelState::Interrupted(progress) => (Stage::Interrupted, progress, (0, 0)),
            ModelState::NoSpace { needs, free } => (Stage::NoSpace, none, (needs, free)),
            ModelState::WrongFile => (Stage::WrongFile, none, (0, 0)),
            ModelState::Checking => (Stage::Checking, none, (0, 0)),
            ModelState::WaitsForMemory => (Stage::WaitsForMemory, none, (0, 0)),
            ModelState::Ready => (Stage::Ready, none, (0, 0)),
            ModelState::Removing => (Stage::Removing, none, (0, 0)),
        };
        BridgeLocalModel {
            name: info.name,
            maker: info.maker,
            license: info.license,
            license_url: info.license_url,
            source: info.source,
            bytes: info.bytes.mirror(),
            memory: info.memory.mirror(),
            update: info.update.mirror(),
            millis_per_row: info.millis_per_row.mirror(),
            stage,
            loaded: progress.loaded.mirror(),
            total: progress.total.mirror(),
            seconds_left: progress.seconds_left.mirror(),
            needs: needs.mirror(),
            has: has.mirror(),
        }
    }
}
