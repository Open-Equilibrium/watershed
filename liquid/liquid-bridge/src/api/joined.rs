use super::database::BridgeField;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeJoinedTable {
    pub id: String,
    pub name: String,
    pub fields: Vec<BridgeField>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeColumnMember {
    pub table: String,
    pub field: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeValueMember {
    pub value: String,
    pub table: String,
    pub option: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeJoinedColumn {
    pub field: BridgeField,
    pub members: Vec<BridgeColumnMember>,
    pub values: Vec<BridgeValueMember>,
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
