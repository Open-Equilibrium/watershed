use flutter_rust_bridge::frb;
use liquid_core::LineStyle;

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

#[frb(sync)]
pub fn typed_formula(formula: String, names: Vec<(String, String)>) -> (String, Option<String>) {
    liquid_core::typed_formula(&formula, names)
}
