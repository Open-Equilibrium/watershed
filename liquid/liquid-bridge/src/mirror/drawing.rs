use liquid_core::{
    Anchor, Binding, Content, Drawing, DrawingStyle, Element, ElementChange, ElementId, Frame,
    InkColor, Media, Pen, Shape,
};

use super::{Mirror, mirrors, same_kinds};
use crate::api::drawing::{
    BridgeAnchor, BridgeBinding, BridgeDrawing, BridgeDrawingEdit, BridgeDrawingStyle,
    BridgeElement, BridgeElementKind, BridgePen, BridgeShape,
};
use crate::api::media::BridgeMedia;
use crate::given::{each, each_given, given};

same_kinds! {
    BridgeDrawingStyle = DrawingStyle { HandDrawn, Clean }
    BridgePen = Pen { Ball, Fountain, Brush, Highlighter }
}

mirrors! {
    (drawing: Drawing) -> BridgeDrawing { style, elements }
    (anchor: Anchor) -> BridgeAnchor { element: anchor.target.mirror(), x, y }
    (binding: Binding) -> BridgeBinding { start, end, centred_in }
    (media: Media) -> BridgeMedia { name, media_type, attachment, size }
}

impl BridgeMedia {
    pub(crate) fn to_core(&self) -> Result<Media, String> {
        Ok(Media {
            name: self.name.clone(),
            media_type: self.media_type.clone(),
            attachment: given(&self.attachment, "attachment")?,
            size: u64::try_from(self.size).unwrap_or(0),
        })
    }
}

fn ink(color: &str) -> Result<InkColor, String> {
    InkColor::parse(color).ok_or_else(|| "a color is a palette name or #rrggbb".to_string())
}

fn width(width: i64) -> Result<u8, String> {
    u8::try_from(width).map_err(|_| "a width is out of range".to_string())
}

impl BridgeAnchor {
    fn to_core(&self) -> Result<Anchor, String> {
        Ok(Anchor {
            target: given(&self.element, "element")?,
            x: self.x,
            y: self.y,
        })
    }
}

impl BridgeBinding {
    fn to_core(&self) -> Result<Binding, String> {
        let anchor =
            |end: &Option<BridgeAnchor>| end.as_ref().map(BridgeAnchor::to_core).transpose();
        Ok(Binding {
            start: anchor(&self.start)?,
            end: anchor(&self.end)?,
            centred_in: given(&self.centred_in, "element")?,
        })
    }
}

impl Mirror<BridgeElement> for (ElementId, Element) {
    fn mirror(self) -> BridgeElement {
        let (id, element) = self;
        let mut read = BridgeElement {
            id: Some(id.mirror()),
            kind: BridgeElementKind::Text,
            x: element.frame.x,
            y: element.frame.y,
            w: element.frame.width,
            h: element.frame.height,
            rotation: element.frame.rotation,
            color: element.color.name(),
            width: element.width.mirror(),
            doc_page: element.doc_page.mirror(),
            pen: BridgePen::Ball,
            points: Vec::new(),
            shape: BridgeShape::Rectangle,
            seed: 0,
            arrowhead: false,
            corners: Vec::new(),
            text: String::new(),
            media: None,
            binding: element.binding.mirror(),
            replaces: None,
        };
        match element.content {
            Content::Stroke { pen, points } => {
                read.kind = BridgeElementKind::Stroke;
                read.pen = pen.mirror();
                read.points = points;
            }
            Content::Shape { shape, seed } => {
                read.kind = BridgeElementKind::Shape;
                read.seed = seed.mirror();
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
                read.media = Some(media.mirror());
            }
        }
        read
    }
}

impl BridgeElement {
    fn content(&self) -> Result<Content, String> {
        let text = self.text.clone();
        Ok(match self.kind {
            BridgeElementKind::Stroke => Content::Stroke {
                pen: self.pen.mirror(),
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
                        corners: <[f64; 6]>::try_from(self.corners.as_slice())
                            .map_err(|_| "a triangle has six corner values")?,
                    },
                },
                seed: u32::try_from(self.seed).map_err(|_| "a seed is a u32")?,
            },
            BridgeElementKind::Text => Content::Text { text },
            BridgeElementKind::Note => Content::Note { text },
            BridgeElementKind::Image => Content::Image {
                media: self
                    .media
                    .as_ref()
                    .ok_or("a picture has its file")?
                    .to_core()?,
            },
        })
    }

    fn to_core(&self) -> Result<Element, String> {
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
            doc_page: u32::try_from(self.doc_page).map_err(|_| "a document page is from 0")?,
            content: self.content()?,
            binding: self.binding.to_core()?,
            replaces: given(&self.replaces, "element")?,
        })
    }
}

impl BridgeDrawingEdit {
    pub(super) fn added(&self) -> Result<Vec<Element>, String> {
        each(&self.add, BridgeElement::to_core)
    }

    pub(super) fn changed(&self) -> Result<Vec<ElementChange>, String> {
        each(&self.change, |changed| {
            Ok(ElementChange {
                id: given(&changed.id, "element")?,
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
    }

    pub(super) fn removed(&self) -> Result<Vec<ElementId>, String> {
        each_given(&self.remove, "element")
    }
}
