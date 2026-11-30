use liquid_core::{
    Anchor, Binding, Content, Drawing, DrawingStyle, Element, ElementChange, ElementId, Frame,
    InkColor, Pen, Shape,
};

use super::media::BridgeMedia;
use super::workspace::id;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeDrawingStyle {
    HandDrawn,
    Clean,
}

impl BridgeDrawingStyle {
    pub(crate) fn to_core(self) -> DrawingStyle {
        match self {
            Self::HandDrawn => DrawingStyle::HandDrawn,
            Self::Clean => DrawingStyle::Clean,
        }
    }

    fn of(style: DrawingStyle) -> Self {
        match style {
            DrawingStyle::HandDrawn => Self::HandDrawn,
            DrawingStyle::Clean => Self::Clean,
        }
    }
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

impl BridgeDrawing {
    pub(crate) fn of(board: Drawing) -> Self {
        Self {
            style: BridgeDrawingStyle::of(board.style),
            elements: board
                .elements
                .into_iter()
                .map(|(id, element)| BridgeElement::of(id, element))
                .collect(),
        }
    }
}

fn ink(color: &str) -> Result<InkColor, String> {
    InkColor::parse(color).ok_or_else(|| "a color is a palette name or #rrggbb".to_string())
}

fn width(width: i64) -> Result<u8, String> {
    u8::try_from(width).map_err(|_| "a width is out of range".to_string())
}

impl BridgeAnchor {
    fn of(anchor: Anchor) -> Self {
        Self {
            element: anchor.target.to_string(),
            x: anchor.x,
            y: anchor.y,
        }
    }

    fn to_core(&self) -> Result<Anchor, String> {
        Ok(Anchor {
            target: id(&Some(self.element.clone()), ElementId::parse, "element")?,
            x: self.x,
            y: self.y,
        })
    }
}

impl BridgeBinding {
    fn of(binding: Binding) -> Self {
        Self {
            start: binding.start.map(BridgeAnchor::of),
            end: binding.end.map(BridgeAnchor::of),
            centred_in: binding.centred_in.map(|centred_in| centred_in.to_string()),
        }
    }

    fn to_core(&self) -> Result<Binding, String> {
        Ok(Binding {
            start: self.start.as_ref().map(BridgeAnchor::to_core).transpose()?,
            end: self.end.as_ref().map(BridgeAnchor::to_core).transpose()?,
            centred_in: self
                .centred_in
                .as_ref()
                .map(|centred_in| id(&Some(centred_in.clone()), ElementId::parse, "element"))
                .transpose()?,
        })
    }
}

impl BridgeElement {
    fn of(id: ElementId, element: Element) -> Self {
        let mut read = Self {
            id: Some(id.to_string()),
            kind: BridgeElementKind::Text,
            x: element.frame.x,
            y: element.frame.y,
            w: element.frame.width,
            h: element.frame.height,
            rotation: element.frame.rotation,
            color: element.color.name(),
            width: i64::from(element.width),
            doc_page: i64::from(element.doc_page),
            pen: BridgePen::Ball,
            points: Vec::new(),
            shape: BridgeShape::Rectangle,
            seed: 0,
            arrowhead: false,
            corners: Vec::new(),
            text: String::new(),
            media: None,
            binding: BridgeBinding::of(element.binding),
            replaces: None,
        };
        match element.content {
            Content::Stroke { pen, points } => {
                read.kind = BridgeElementKind::Stroke;
                read.pen = match pen {
                    Pen::Ball => BridgePen::Ball,
                    Pen::Fountain => BridgePen::Fountain,
                    Pen::Brush => BridgePen::Brush,
                    Pen::Highlighter => BridgePen::Highlighter,
                };
                read.points = points;
            }
            Content::Shape { shape, seed } => {
                read.kind = BridgeElementKind::Shape;
                read.seed = i64::from(seed);
                read.shape = match shape {
                    Shape::Line { arrowhead } => {
                        read.arrowhead = arrowhead;
                        BridgeShape::Line
                    }
                    Shape::Rectangle => BridgeShape::Rectangle,
                    Shape::Ellipse => BridgeShape::Ellipse,
                    Shape::Triangle { corners } => {
                        read.corners = corners.to_vec();
                        BridgeShape::Triangle
                    }
                };
            }
            Content::Text { text } => read.text = text,
            Content::Note { text } => {
                read.kind = BridgeElementKind::Note;
                read.text = text;
            }
            Content::Image { media } => {
                read.kind = BridgeElementKind::Image;
                read.media = Some(BridgeMedia::of(media));
            }
        }
        read
    }

    fn to_core(&self) -> Result<Element, String> {
        let content = match self.kind {
            BridgeElementKind::Stroke => Content::Stroke {
                pen: match self.pen {
                    BridgePen::Ball => Pen::Ball,
                    BridgePen::Fountain => Pen::Fountain,
                    BridgePen::Brush => Pen::Brush,
                    BridgePen::Highlighter => Pen::Highlighter,
                },
                points: self.points.clone(),
            },
            BridgeElementKind::Shape => Content::Shape {
                shape: match self.shape {
                    BridgeShape::Line => Shape::Line {
                        arrowhead: self.arrowhead,
                    },
                    BridgeShape::Rectangle => Shape::Rectangle,
                    BridgeShape::Ellipse => Shape::Ellipse,
                    BridgeShape::Triangle => Shape::Triangle {
                        corners: self
                            .corners
                            .clone()
                            .try_into()
                            .map_err(|_| "a triangle has six corner values".to_string())?,
                    },
                },
                seed: u32::try_from(self.seed).map_err(|_| "a seed is a u32".to_string())?,
            },
            BridgeElementKind::Text => Content::Text {
                text: self.text.clone(),
            },
            BridgeElementKind::Note => Content::Note {
                text: self.text.clone(),
            },
            BridgeElementKind::Image => Content::Image {
                media: self
                    .media
                    .as_ref()
                    .ok_or_else(|| "a picture has its file".to_string())?
                    .to_core()?,
            },
        };
        Ok(Element {
            frame: Frame {
                x: self.x,
                y: self.y,
                width: self.w,
                height: self.h,
                rotation: self.rotation,
            },
            color: ink(&self.color)?,
            width: width(self.width)?,
            doc_page: u32::try_from(self.doc_page)
                .map_err(|_| "a document page is from 0".to_string())?,
            content,
            binding: self.binding.to_core()?,
            replaces: self
                .replaces
                .as_ref()
                .map(|_| id(&self.replaces, ElementId::parse, "element"))
                .transpose()?,
        })
    }
}

type Edit = (Vec<Element>, Vec<ElementChange>, Vec<ElementId>);

impl BridgeDrawingEdit {
    pub(crate) fn to_core(&self) -> Result<Edit, String> {
        let add = self
            .add
            .iter()
            .map(BridgeElement::to_core)
            .collect::<Result<_, _>>()?;
        let change = self
            .change
            .iter()
            .map(|changed| {
                Ok(ElementChange {
                    id: id(&Some(changed.id.clone()), ElementId::parse, "element")?,
                    frame: Frame {
                        x: changed.x,
                        y: changed.y,
                        width: changed.w,
                        height: changed.h,
                        rotation: changed.rotation,
                    },
                    color: ink(&changed.color)?,
                    width: width(changed.width)?,
                    text: changed.text.clone(),
                    arrowhead: changed.arrowhead,
                    binding: changed.binding.to_core()?,
                })
            })
            .collect::<Result<_, String>>()?;
        let remove = self
            .remove
            .iter()
            .map(|removed| id(&Some(removed.clone()), ElementId::parse, "element"))
            .collect::<Result<_, _>>()?;
        Ok((add, change, remove))
    }
}
