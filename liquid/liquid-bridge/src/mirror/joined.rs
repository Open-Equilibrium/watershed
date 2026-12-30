use liquid_core::{Conversion, JoinedColumn};

use super::mirrors;
use crate::api::joined::{BridgeConversion, BridgeJoinedColumn};

mirrors! {
    (told: Conversion) -> BridgeConversion { values, fitting, kept }
    (column: JoinedColumn) -> BridgeJoinedColumn { field, members, values, shown, named, check }
}
