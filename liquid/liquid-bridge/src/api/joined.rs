use liquid_core::{ColumnMember, ValueMember};

use super::database::BridgeField;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeJoinedTable {
    pub id: String,
    pub name: String,
    pub fields: Vec<BridgeField>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeJoinedColumn {
    pub field: BridgeField,
    pub members: Vec<ColumnMember>,
    pub values: Vec<ValueMember>,
    pub shown: bool,
    pub named: bool,
    pub check: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeConversion {
    pub values: i64,
    pub fitting: i64,
    pub kept: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeJoinedTables {
    pub tables: Vec<BridgeJoinedTable>,
    pub columns: Vec<BridgeJoinedColumn>,
    pub incomplete: bool,
}
