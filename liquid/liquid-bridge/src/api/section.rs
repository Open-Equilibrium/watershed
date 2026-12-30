use super::workspace::BridgeTextStyle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeMarkKind {
    Bold,
    Italic,
    Strike,
    Code,
    Link,
    Value,
    Mention,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMark {
    pub kind: BridgeMarkKind,
    pub url: Option<String>,
    pub formula: Option<String>,
    pub shown: Option<String>,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSectionEditKind {
    Splice,
    Insert,
    Split,
    Style,
    Mark,
    Unmark,
    Clear,
    Value,
    Indent,
    Callout,
    Append,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeCalloutKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCallout {
    pub kind: BridgeCalloutKind,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSectionEdit {
    pub kind: BridgeSectionEditKind,
    pub at: i64,
    pub end: i64,
    pub text: String,
    pub style: BridgeTextStyle,
    pub marks: Vec<BridgeMark>,
    pub level: u8,
    pub callout: Option<BridgeCallout>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRun {
    pub text: String,
    pub marks: Vec<BridgeMark>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeParagraph {
    pub id: String,
    pub style: BridgeTextStyle,
    pub indent: u8,
    pub callout: Option<BridgeCallout>,
    pub runs: Vec<BridgeRun>,
}

#[flutter_rust_bridge::frb(sync)]
pub fn mention_days(query: String, today: String) -> Vec<(String, String)> {
    liquid_core::mention_days(&query, &today)
}
