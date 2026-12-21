use super::media::BridgeMedia;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeDrawingStyle {
    HandDrawn,
    Clean,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeElementKind {
    Stroke,
    Shape,
    Text,
    Note,
    Image,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgePen {
    Ball,
    Fountain,
    Brush,
    Highlighter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeShape {
    Line,
    Rectangle,
    Ellipse,
    Triangle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeAnchor {
    pub element: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BridgeBinding {
    pub start: Option<BridgeAnchor>,
    pub end: Option<BridgeAnchor>,
    pub centred_in: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeElement {
    pub id: Option<String>,
    pub kind: BridgeElementKind,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub rotation: f64,
    pub color: String,
    pub width: i64,
    pub doc_page: i64,
    pub pen: BridgePen,
    pub points: Vec<u8>,
    pub shape: BridgeShape,
    pub seed: i64,
    pub arrowhead: bool,
    pub corners: Vec<f64>,
    pub text: String,
    pub media: Option<BridgeMedia>,
    pub binding: BridgeBinding,
    pub replaces: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeElementChange {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub rotation: f64,
    pub color: String,
    pub width: i64,
    pub text: Option<String>,
    pub arrowhead: Option<bool>,
    pub binding: BridgeBinding,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BridgeDrawingEdit {
    pub add: Vec<BridgeElement>,
    pub change: Vec<BridgeElementChange>,
    pub remove: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeDrawing {
    pub style: BridgeDrawingStyle,
    pub elements: Vec<BridgeElement>,
}
