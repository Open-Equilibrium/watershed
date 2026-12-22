use liquid_core::{ColumnMember, JoinedColumn, ValueMember};

use super::{Mirror, mirrors};
use crate::api::joined::{BridgeColumnMember, BridgeJoinedColumn, BridgeValueMember};

mirrors! {
    (member: ColumnMember) -> BridgeColumnMember { table, field }
    (member: ValueMember) -> BridgeValueMember { value, table, option }
    (column: JoinedColumn) -> BridgeJoinedColumn { field, members, values, shown, named, check }
}
