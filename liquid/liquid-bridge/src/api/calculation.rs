use liquid_core::LineStyle;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLineSetup {
    pub label: String,
    pub formula: String,
    pub style: LineStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeValueKind {
    Blank,
    Number,
    Text,
    Bool,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLine {
    pub id: String,
    pub label: String,
    pub formula: String,
    pub style: LineStyle,
    pub value: String,
    pub kind: BridgeValueKind,
    pub references: Vec<Option<String>>,
}
