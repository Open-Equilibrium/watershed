use liquid_core::{ColumnMember, Conversion, JoinedColumn, ValueMember};

use super::mirrors;
use crate::api::joined::{
    BridgeColumnMember, BridgeConversion, BridgeJoinedColumn, BridgeValueMember,
};

mirrors! {
    (member: ColumnMember) -> BridgeColumnMember { table, field }
    (member: ValueMember) -> BridgeValueMember { value, table, option }
    (told: Conversion) -> BridgeConversion { values, fitting, kept }
    (column: JoinedColumn) -> BridgeJoinedColumn { field, members, values, shown, named, check }
}
