#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeLineStyle {
    Plain,
    Heading,
    Subtotal,
    Total,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLineSetup {
    pub label: String,
    pub formula: String,
    pub style: BridgeLineStyle,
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
    pub style: BridgeLineStyle,
    pub value: String,
    pub kind: BridgeValueKind,
    pub references: Vec<Option<String>>,
}
