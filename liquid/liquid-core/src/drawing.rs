use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::ops::Range;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ReadDoc, ScalarValue, ScalarValueRef, ValueRef};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::model::{self, BLOCKS, DELETED, KIND, SORT, STYLE};
use crate::sort_key::{Gone, Ordered, Spot, order};
use crate::{BlockId, BlockKind, ElementId, Error, Media, Place};

pub(crate) const ELEMENTS: &str = "elements";
const X: &str = "x";
const Y: &str = "y";
const W: &str = "w";
const H: &str = "h";
const ROTATION: &str = "rotation";
const COLOR: &str = "color";
const WIDTH: &str = "width";
const PEN: &str = "pen";
const POINTS: &str = "points";
const COUNT: &str = "count";
const SHAPE: &str = "shape";
const SEED: &str = "seed";
const ARROWHEAD: &str = "arrowhead";
const CORNERS: &str = "corners";
const TEXT: &str = "text";
const NOTE: &str = "note";
const IMAGE: &str = "image";
const DOC_PAGE: &str = "doc-page";
const BINDING_START: &str = "binding-start";
const BINDING_START_X: &str = "binding-start-x";
const BINDING_START_Y: &str = "binding-start-y";
const BINDING_END: &str = "binding-end";
const BINDING_END_X: &str = "binding-end-x";
const BINDING_END_Y: &str = "binding-end-y";
const BINDING_CENTRED_IN: &str = "binding-centred-in";

const TEST_SCALE: usize = if cfg!(test) { 10 } else { 1 };
pub const MAX_ELEMENTS: usize = 10_000 / TEST_SCALE;
pub const MAX_DOC_PAGES: u32 = 2_000;
pub const MAX_POINTS: usize = 10_000 / TEST_SCALE / TEST_SCALE;
pub const MAX_BOARD_POINTS: usize = 1_000_000 / TEST_SCALE / TEST_SCALE;
pub const MAX_DRAWING_ELEMENTS: usize = 10 * MAX_ELEMENTS;
pub const MAX_DRAWING_POINTS: usize = 10 * MAX_BOARD_POINTS;
pub const MAX_ELEMENT_TEXT: usize = 10_000;
const MAX_COORDINATE: f64 = 1e7;
const MAX_ANCHOR: f64 = 2.0;
const POINT: usize = 12;

stored_words::stored_words! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum DrawingStyle {
        HandDrawn = "hand-drawn",
        Clean = "clean",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawing {
    pub style: DrawingStyle,
    pub elements: Vec<(ElementId, Element)>,
    pub until: u32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rotation: f64,
}

impl PartialEq for Frame {
    fn eq(&self, other: &Self) -> bool {
        self.values().map(f64::to_bits) == other.values().map(f64::to_bits)
    }
}

impl Eq for Frame {}

impl Frame {
    fn values(&self) -> [f64; 5] {
        [self.x, self.y, self.width, self.height, self.rotation]
    }

    fn valid(&self) -> bool {
        self.values()
            .iter()
            .all(|value| value.is_finite() && value.abs() <= MAX_COORDINATE)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InkColor {
    Text,
    Data1,
    Data2,
    Data3,
    Yellow,
    Green,
    Blue,
    Pink,
    Purple,
    Rgb { red: u8, green: u8, blue: u8 },
}

stored_words::stored_words! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Pen {
        Ball = "ball",
        Fountain = "fountain",
        Brush = "brush",
        Highlighter = "highlighter",
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Shape {
    Line { arrowhead: bool },
    Rectangle,
    Ellipse,
    Triangle { corners: [f64; 6] },
}

impl PartialEq for Shape {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Line { arrowhead: a }, Self::Line { arrowhead: b }) => a == b,
            (Self::Rectangle, Self::Rectangle) | (Self::Ellipse, Self::Ellipse) => true,
            (Self::Triangle { corners: a }, Self::Triangle { corners: b }) => {
                a.map(f64::to_bits) == b.map(f64::to_bits)
            }
            _ => false,
        }
    }
}

impl Eq for Shape {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Anchor {
    pub target: ElementId,
    pub x: f64,
    pub y: f64,
}

impl PartialEq for Anchor {
    fn eq(&self, other: &Self) -> bool {
        self.target == other.target
            && self.x.to_bits() == other.x.to_bits()
            && self.y.to_bits() == other.y.to_bits()
    }
}

impl Eq for Anchor {}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub start: Option<Anchor>,
    pub end: Option<Anchor>,
    pub centred_in: Option<ElementId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content {
    Stroke {
        pen: Pen,
        #[serde(serialize_with = "hex", deserialize_with = "unhex")]
        points: Vec<u8>,
    },
    Shape {
        shape: Shape,
        seed: u32,
    },
    Text {
        text: String,
    },
    Note {
        text: String,
    },
    Image {
        media: Media,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Element {
    pub frame: Frame,
    pub color: InkColor,
    pub width: u8,
    pub doc_page: u32,
    pub content: Content,
    pub binding: Binding,
    pub replaces: Option<ElementId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementChange {
    pub doc_page: Option<u32>,
    pub id: ElementId,
    pub frame: Frame,
    pub color: InkColor,
    pub width: u8,
    pub text: Option<String>,
    pub arrowhead: Option<bool>,
    pub binding: Binding,
}

fn hex<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(text, "{byte:02x}").expect("writing to a String");
    }
    serializer.serialize_str(&text)
}

fn unhex<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    let text = String::deserialize(deserializer)?;
    (0..text.len())
        .step_by(2)
        .map(|at| {
            text.get(at..at + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or_else(|| serde::de::Error::custom("points are no hex"))
        })
        .collect()
}

impl InkColor {
    pub fn name(self) -> String {
        let named = match self {
            Self::Text => "text",
            Self::Data1 => "data-1",
            Self::Data2 => "data-2",
            Self::Data3 => "data-3",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Pink => "pink",
            Self::Purple => "purple",
            Self::Rgb { red, green, blue } => {
                return format!("#{red:02x}{green:02x}{blue:02x}");
            }
        };
        named.to_string()
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "text" => Self::Text,
            "data-1" => Self::Data1,
            "data-2" => Self::Data2,
            "data-3" => Self::Data3,
            "yellow" => Self::Yellow,
            "green" => Self::Green,
            "blue" => Self::Blue,
            "pink" => Self::Pink,
            "purple" => Self::Purple,
            hex => {
                let digits = hex.strip_prefix('#').filter(|digits| {
                    digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
                })?;
                let channel = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
                Self::Rgb {
                    red: channel(0)?,
                    green: channel(2)?,
                    blue: channel(4)?,
                }
            }
        })
    }
}

fn largest_width(text: bool) -> u8 {
    if text { 3 } else { 2 }
}

fn shape_name(shape: &Shape) -> &'static str {
    match shape {
        Shape::Line { .. } => "line",
        Shape::Rectangle => "rectangle",
        Shape::Ellipse => "ellipse",
        Shape::Triangle { .. } => "triangle",
    }
}

pub(crate) fn create(doc: &mut AutoCommit, block: &BlockId) -> Result<(), Error> {
    let entry = model::insert(
        doc,
        BLOCKS,
        block.as_str(),
        &[
            (KIND, "whiteboard"),
            (STYLE, DrawingStyle::HandDrawn.word()),
        ],
    )?;
    doc.put_object(&entry, ELEMENTS, ObjType::Map)?;
    Ok(())
}

pub(crate) fn begin(doc: &mut AutoCommit, entry: &ObjId) -> Result<(), Error> {
    if model::child(doc, entry, ELEMENTS).is_none() {
        doc.put_object(entry, ELEMENTS, ObjType::Map)?;
    }
    Ok(())
}

fn holder(doc: &AutoCommit, block: &BlockId) -> Result<(ObjId, bool), Error> {
    if let Some(entry) = model::of_kind(doc, block.as_str(), BlockKind::Whiteboard) {
        return Ok((entry, false));
    }
    let entry = model::of_kind(doc, block.as_str(), BlockKind::Media).ok_or(Error::NotFound)?;
    Ok((entry, true))
}

fn elements_for_writing(doc: &AutoCommit, block: &BlockId) -> Result<(ObjId, ObjId), Error> {
    let (entry, _) = holder(doc, block)?;
    let elements = model::child(doc, &entry, ELEMENTS).ok_or(Error::NotFound)?;
    Ok((entry, elements))
}

impl<S: crate::Store> crate::Workspace<S> {
    pub fn keep_drawing_frames(
        &mut self,
        page: &crate::PageId,
        block: &BlockId,
        changes: &mut [ElementChange],
    ) -> Result<(), Error> {
        let doc = self.page_doc(page)?;
        let (_, elements) = elements_for_writing(doc, block)?;
        for change in changes {
            let id = change.id.as_str();
            let obj = model::live_in(doc, &elements, id).ok_or(Error::NotFound)?;
            let stored = Stored::read(doc, id.to_owned(), obj);
            change.doc_page = None;
            change.frame = stored.frame().ok_or(Error::WrongKind)?;
            change.binding = stored.binding();
        }
        Ok(())
    }
}

pub(crate) fn set_style(
    doc: &mut AutoCommit,
    block: &BlockId,
    style: DrawingStyle,
) -> Result<(), Error> {
    let (entry, _) = holder(doc, block)?;
    doc.put(&entry, STYLE, style.word())?;
    Ok(())
}

pub(crate) fn read(
    doc: &AutoCommit,
    block: &BlockId,
    pages: Range<u32>,
) -> Result<Option<Drawing>, Error> {
    let Ok((entry, _)) = holder(doc, block) else {
        return Ok(None);
    };
    let style = model::string(doc, &entry, STYLE)
        .and_then(|style| DrawingStyle::of(&style))
        .unwrap_or(DrawingStyle::HandDrawn);
    let Some(elements) = model::child(doc, &entry, ELEMENTS) else {
        return Ok(Some(Drawing {
            style,
            elements: Vec::new(),
            until: pages.end,
        }));
    };
    let mut shown: Vec<_> = Stored::every(doc, &elements)
        .filter(|stored| !stored.erased && pages.contains(&stored.doc_page()))
        .collect();
    let mut per_page = BTreeMap::new();
    for stored in &shown {
        *per_page.entry(stored.doc_page()).or_insert(0usize) += stored.count();
    }
    let mut until = pages.end;
    let mut read_points = 0;
    for (page, points) in per_page {
        if read_points > 0 && read_points + points > MAX_BOARD_POINTS {
            shown.retain(|stored| stored.doc_page() < page);
            until = page;
            break;
        }
        read_points += points;
    }
    shown.sort_by(order);
    let mut read = Vec::with_capacity(shown.len());
    for stored in shown {
        let Some(mut element) = stored.element(doc) else {
            continue;
        };
        if let Content::Stroke { points, .. } = &mut element.content {
            let Some((automerge::Value::Scalar(value), _)) = doc.get(&stored.obj, POINTS)? else {
                continue;
            };
            let ScalarValue::Bytes(bytes) = value.as_ref() else {
                continue;
            };
            if bytes.is_empty() || bytes.len() % POINT != 0 {
                continue;
            }
            points.clone_from(bytes);
        }
        read.push((ElementId::stored(&stored.id), element));
    }
    Ok(Some(Drawing {
        style,
        elements: read,
        until,
    }))
}

pub(crate) fn removed_elements(
    doc: &AutoCommit,
    block: &BlockId,
    ids: &[ElementId],
) -> Result<impl PartialEq + use<>, Error> {
    let (entry, _) = holder(doc, block)?;
    let elements = model::child(doc, &entry, ELEMENTS).ok_or(Error::NotFound)?;
    ids.iter()
        .map(|id| {
            let obj = model::live_in(doc, &elements, id.as_str()).ok_or(Error::NotFound)?;
            crate::patch::contents(doc, &obj)
        })
        .collect::<Result<Vec<_>, _>>()
}

pub(crate) fn edit(
    doc: &mut AutoCommit,
    block: &BlockId,
    add: &[Element],
    change: &[ElementChange],
    remove: &[ElementId],
) -> Result<Vec<ElementId>, Error> {
    let (_, paged) = holder(doc, block)?;
    let last = if paged { MAX_DOC_PAGES - 1 } else { 0 };
    for element in add {
        check(element)?;
        if element.doc_page > last {
            return Err(Error::WrongKind);
        }
    }
    for changed in change {
        if changed.doc_page.is_some_and(|page| page > last)
            || !changed.frame.valid()
            || changed
                .text
                .as_ref()
                .is_some_and(|text| text.chars().count() > MAX_ELEMENT_TEXT)
        {
            return Err(Error::WrongKind);
        }
    }
    let (_, elements) = elements_for_writing(doc, block)?;
    let (mut live, erased): (Vec<Stored>, Vec<Stored>) =
        Stored::every(doc, &elements).partition(|stored| !stored.erased);
    let placed = |stored: &[Stored]| {
        let mut placed: Vec<Gone> = stored.iter().map(Stored::placed).collect();
        placed.sort_by(order);
        placed
    };
    let (mut stack, gone) = match add {
        [] => (Vec::new(), Vec::new()),
        _ => (placed(&live), placed(&erased)),
    };
    let (mut pages, mut all) = tally(live.iter().chain(&erased).map(Stored::held));
    for id in remove {
        let at = live
            .iter()
            .position(|stored| stored.id == id.as_str())
            .ok_or(Error::NotFound)?;
        let gone = live.remove(at);
        let held = pages.entry(gone.doc_page()).or_default();
        held.0 -= 1;
        held.1 -= gone.count();
        model::mark_deleted(doc, &gone.obj)?;
    }
    for changed in change {
        let stored = live
            .iter()
            .find(|stored| stored.id == changed.id.as_str())
            .ok_or(Error::NotFound)?;
        let kind = stored.text(KIND);
        if changed.width > largest_width(kind == Some(TEXT)) {
            return Err(Error::WrongKind);
        }
        if changed.text.is_some() && !matches!(kind, Some(TEXT | NOTE)) {
            return Err(Error::WrongKind);
        }
        if changed.arrowhead.is_some() && stored.text(SHAPE) != Some("line") {
            return Err(Error::WrongKind);
        }
        let line = kind == Some("shape") && stored.text(SHAPE) == Some("line");
        if !binding_fits(&changed.binding, kind == Some(TEXT), line) {
            return Err(Error::WrongKind);
        }
        let obj = stored.obj.clone();
        if let Some(page) = changed.doc_page {
            doc.put(&obj, DOC_PAGE, u64::from(page))?;
        }
        put_frame(doc, &obj, &changed.frame)?;
        doc.put(&obj, COLOR, changed.color.name())?;
        doc.put(&obj, WIDTH, u64::from(changed.width))?;
        if let Some(text) = &changed.text {
            doc.put(&obj, TEXT, text.as_str())?;
        }
        if let Some(arrowhead) = changed.arrowhead {
            doc.put(&obj, ARROWHEAD, arrowhead)?;
        }
        put_binding(doc, &obj, &changed.binding)?;
    }
    if change
        .iter()
        .any(|changed| changed.text.is_some() || changed.doc_page.is_some())
    {
        (pages, all) = tally(Stored::every(doc, &elements).map(|s| s.held()));
    }
    for element in add {
        let points = point_count(element);
        let held = pages.entry(element.doc_page).or_default();
        held.0 += 1;
        held.1 += points;
        all.0 += 1;
        all.1 += points;
    }
    if pages
        .values()
        .any(|held| held.0 > MAX_ELEMENTS || held.1 > MAX_BOARD_POINTS)
    {
        let full = if paged {
            "This page"
        } else {
            "This Whiteboard"
        };
        return Err(Error::Refused(format!(
            "{full} is full. Erase something to make room."
        )));
    }
    let (most, most_points) = match paged {
        true => (MAX_DRAWING_ELEMENTS, MAX_DRAWING_POINTS),
        false => (3 * MAX_ELEMENTS, 3 * MAX_BOARD_POINTS),
    };
    if all.0 > most || all.1 > most_points {
        let full = if paged {
            "This file"
        } else {
            "This Whiteboard"
        };
        return Err(Error::Refused(format!(
            "{full} is full, as what was erased counts too."
        )));
    }
    let mut ids = Vec::with_capacity(add.len());
    let mut stacked: HashMap<String, String> = HashMap::new();
    for element in add {
        let id = ElementId::new()?;
        let place = element.replaces.as_ref().map_or(Place::Last, |replaced| {
            Place::After(
                stacked
                    .get(replaced.as_str())
                    .map_or(replaced.as_str(), String::as_str),
            )
        });
        let sort = crate::sort_key::at(&stack, &gone, place)?;
        write(doc, &elements, &id, &sort, element)?;
        let added = (sort, id.to_string());
        let index = stack.partition_point(|item| order(item, &added).is_lt());
        stack.insert(index, added);
        if let Some(replaced) = &element.replaces {
            stacked.insert(replaced.as_str().to_string(), id.as_str().to_string());
        }
        ids.push(id);
    }
    Ok(ids)
}

fn tally(
    stored: impl Iterator<Item = (u32, usize, bool)>,
) -> (HashMap<u32, (usize, usize)>, (usize, usize)) {
    let mut pages: HashMap<u32, (usize, usize)> = HashMap::new();
    let mut all = (0, 0);
    for (page, count, erased) in stored {
        if !erased {
            let held = pages.entry(page).or_default();
            held.0 += 1;
            held.1 += count;
        }
        all.0 += 1;
        all.1 += count;
    }
    (pages, all)
}

fn point_count(element: &Element) -> usize {
    match &element.content {
        Content::Stroke { points, .. } => points.len() / POINT,
        Content::Text { text } | Content::Note { text } => text.chars().count(),
        _ => 0,
    }
}

fn anchor_fits(anchor: &Anchor) -> bool {
    anchor.x.is_finite()
        && anchor.y.is_finite()
        && anchor.x.abs() <= MAX_ANCHOR
        && anchor.y.abs() <= MAX_ANCHOR
}

fn binding_fits(binding: &Binding, text: bool, line: bool) -> bool {
    binding
        .start
        .iter()
        .chain(binding.end.iter())
        .all(anchor_fits)
        && (line || (binding.start.is_none() && binding.end.is_none()))
        && (text || binding.centred_in.is_none())
}

fn check(element: &Element) -> Result<(), Error> {
    let text = matches!(element.content, Content::Text { .. });
    if !element.frame.valid() || element.width > largest_width(text) {
        return Err(Error::WrongKind);
    }
    let line = matches!(
        element.content,
        Content::Shape {
            shape: Shape::Line { .. },
            ..
        }
    );
    if !binding_fits(&element.binding, text, line) {
        return Err(Error::WrongKind);
    }
    match &element.content {
        Content::Stroke { points, .. } => {
            if points.is_empty() || points.len() % POINT != 0 {
                return Err(Error::WrongKind);
            }
            if points.len() / POINT > MAX_POINTS {
                return Err(Error::TooMany);
            }
            let finite = points
                .as_chunks::<4>()
                .0
                .iter()
                .all(|value| f32::from_le_bytes(*value).is_finite());
            if !finite {
                return Err(Error::WrongKind);
            }
        }
        Content::Shape {
            shape: Shape::Triangle { corners },
            ..
        } => {
            if !corners.iter().all(|corner| (0.0..=1.0).contains(corner)) {
                return Err(Error::WrongKind);
            }
        }
        Content::Shape { .. } => {}
        Content::Text { text } | Content::Note { text } => {
            if text.chars().count() > MAX_ELEMENT_TEXT {
                return Err(Error::WrongKind);
            }
        }
        Content::Image { .. } => {}
    }
    Ok(())
}

fn put_binding(doc: &mut AutoCommit, obj: &ObjId, binding: &Binding) -> Result<(), Error> {
    put_anchor(
        doc,
        obj,
        [BINDING_START, BINDING_START_X, BINDING_START_Y],
        binding.start.as_ref(),
    )?;
    put_anchor(
        doc,
        obj,
        [BINDING_END, BINDING_END_X, BINDING_END_Y],
        binding.end.as_ref(),
    )?;
    match &binding.centred_in {
        Some(centred_in) => doc.put(obj, BINDING_CENTRED_IN, centred_in.as_str())?,
        None => clear(doc, obj, BINDING_CENTRED_IN)?,
    }
    Ok(())
}

fn put_anchor(
    doc: &mut AutoCommit,
    obj: &ObjId,
    [target, x, y]: [&str; 3],
    anchor: Option<&Anchor>,
) -> Result<(), Error> {
    match anchor {
        Some(anchor) => {
            doc.put(obj, target, anchor.target.as_str())?;
            doc.put(obj, x, anchor.x + 0.0)?;
            doc.put(obj, y, anchor.y + 0.0)?;
        }
        None => {
            for key in [target, x, y] {
                clear(doc, obj, key)?;
            }
        }
    }
    Ok(())
}

fn clear(doc: &mut AutoCommit, obj: &ObjId, key: &str) -> Result<(), Error> {
    if doc.get(obj, key)?.is_some() {
        doc.delete(obj, key)?;
    }
    Ok(())
}

fn put_frame(doc: &mut AutoCommit, obj: &ObjId, frame: &Frame) -> Result<(), Error> {
    for (key, value) in [X, Y, W, H, ROTATION].into_iter().zip(frame.values()) {
        doc.put(obj, key, value + 0.0)?;
    }
    Ok(())
}

fn write(
    doc: &mut AutoCommit,
    elements: &ObjId,
    id: &ElementId,
    sort: &str,
    element: &Element,
) -> Result<(), Error> {
    let obj = doc.put_object(elements, id.as_str(), ObjType::Map)?;
    doc.put(&obj, SORT, sort)?;
    doc.put(&obj, DELETED, false)?;
    put_frame(doc, &obj, &element.frame)?;
    doc.put(&obj, COLOR, element.color.name())?;
    doc.put(&obj, WIDTH, u64::from(element.width))?;
    put_binding(doc, &obj, &element.binding)?;
    if element.doc_page > 0 {
        doc.put(&obj, DOC_PAGE, u64::from(element.doc_page))?;
    }
    match &element.content {
        Content::Stroke { pen, points } => {
            doc.put(&obj, KIND, "stroke")?;
            doc.put(&obj, PEN, pen.word())?;
            doc.put(&obj, POINTS, ScalarValue::Bytes(points.clone()))?;
            doc.put(&obj, COUNT, (points.len() / POINT) as u64)?;
        }
        Content::Shape { shape, seed } => {
            doc.put(&obj, KIND, "shape")?;
            doc.put(&obj, SHAPE, shape_name(shape))?;
            doc.put(&obj, SEED, u64::from(*seed))?;
            match shape {
                Shape::Line { arrowhead } => doc.put(&obj, ARROWHEAD, *arrowhead)?,
                Shape::Triangle { corners } => {
                    let bytes = corners.iter().flat_map(|c| c.to_le_bytes()).collect();
                    doc.put(&obj, CORNERS, ScalarValue::Bytes(bytes))?;
                }
                Shape::Rectangle | Shape::Ellipse => {}
            }
        }
        Content::Text { text } => {
            doc.put(&obj, KIND, TEXT)?;
            doc.put(&obj, TEXT, text.as_str())?;
        }
        Content::Note { text } => {
            doc.put(&obj, KIND, NOTE)?;
            doc.put(&obj, TEXT, text.as_str())?;
        }
        Content::Image { media } => {
            doc.put(&obj, KIND, IMAGE)?;
            model::put_file(doc, &obj, media)?;
        }
    }
    Ok(())
}

struct Stored {
    id: String,
    obj: ObjId,
    sort: Option<String>,
    texts: Vec<(String, String)>,
    numbers: Vec<(String, f64)>,
    arrowhead: bool,
    corners: Option<[f64; 6]>,
    erased: bool,
}

impl Ordered for Stored {
    fn spot(&self) -> Spot<'_> {
        (crate::sort_key::usable(self.sort.as_deref()), &self.id)
    }
}

impl Stored {
    fn placed(&self) -> Gone {
        let sort = crate::sort_key::usable(self.sort.as_deref());
        (sort.unwrap_or_default().to_owned(), self.id.clone())
    }

    fn every(doc: &AutoCommit, elements: &ObjId) -> impl Iterator<Item = Stored> {
        doc.map_range(elements, ..)
            .filter(|item| matches!(item.value, ValueRef::Object(ObjType::Map)))
            .map(move |item| Self::read(doc, item.key.to_string(), item.id()))
    }

    fn read(doc: &AutoCommit, id: String, obj: ObjId) -> Self {
        let mut stored = Self {
            id,
            obj,
            sort: None,
            texts: Vec::new(),
            numbers: Vec::new(),
            arrowhead: false,
            corners: None,
            erased: false,
        };
        for field in doc.map_range(&stored.obj, ..) {
            let key = field.key.to_string();
            match field.value {
                ValueRef::Scalar(ScalarValueRef::Boolean(deleted)) if key == DELETED => {
                    stored.erased = deleted;
                }
                ValueRef::Scalar(ScalarValueRef::Str(text)) if key == SORT => {
                    stored.sort = Some(text.to_string());
                }
                ValueRef::Scalar(ScalarValueRef::Str(text)) => {
                    stored.texts.push((key, text.to_string()));
                }
                ValueRef::Scalar(ScalarValueRef::F64(number)) => stored.numbers.push((key, number)),
                ValueRef::Scalar(ScalarValueRef::Uint(number)) => {
                    stored.numbers.push((key, number as f64));
                }
                ValueRef::Scalar(ScalarValueRef::Boolean(flag)) if key == ARROWHEAD => {
                    stored.arrowhead = flag
                }
                ValueRef::Scalar(ScalarValueRef::Bytes(bytes)) if key == CORNERS => {
                    if let Ok(chunks) = <&[[u8; 8]; 6]>::try_from(bytes.as_chunks::<8>().0) {
                        stored.corners = Some(chunks.map(f64::from_le_bytes));
                    }
                }
                _ => {}
            }
        }
        stored
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.texts
            .iter()
            .find(|(field, _)| field == key)
            .map(|(_, value)| value.as_str())
    }

    fn number(&self, key: &str) -> Option<f64> {
        self.numbers
            .iter()
            .find(|(field, _)| field == key)
            .map(|(_, value)| *value)
    }

    fn doc_page(&self) -> u32 {
        self.number(DOC_PAGE).map_or(0, |page| page as u32)
    }

    fn count(&self) -> usize {
        match self.text(KIND) {
            Some("stroke") => self.number(COUNT).map_or(0, |count| count as usize),
            Some(TEXT | NOTE) => self.text(TEXT).map_or(0, |text| text.chars().count()),
            _ => 0,
        }
    }

    fn held(&self) -> (u32, usize, bool) {
        (self.doc_page(), self.count(), self.erased)
    }

    fn frame(&self) -> Option<Frame> {
        Some(Frame {
            x: self.number(X)?,
            y: self.number(Y)?,
            width: self.number(W)?,
            height: self.number(H)?,
            rotation: self.number(ROTATION)?,
        })
    }

    fn element(&self, doc: &AutoCommit) -> Option<Element> {
        let frame = self.frame()?;
        let color = InkColor::parse(self.text(COLOR)?)?;
        let text = self.text(KIND) == Some(TEXT);
        let width = self
            .number(WIDTH)
            .filter(|width| *width <= f64::from(largest_width(text)))? as u8;
        let content = match self.text(KIND)? {
            "stroke" => Content::Stroke {
                pen: Pen::of(self.text(PEN)?)?,
                points: Vec::new(),
            },
            "shape" => Content::Shape {
                shape: match self.text(SHAPE)? {
                    "line" => Shape::Line {
                        arrowhead: self.arrowhead,
                    },
                    "rectangle" => Shape::Rectangle,
                    "ellipse" => Shape::Ellipse,
                    "triangle" => Shape::Triangle {
                        corners: self.corners?,
                    },
                    _ => return None,
                },
                seed: self.number(SEED)? as u32,
            },
            TEXT => Content::Text {
                text: self.text(TEXT)?.to_string(),
            },
            NOTE => Content::Note {
                text: self.text(TEXT)?.to_string(),
            },
            IMAGE => Content::Image {
                media: model::file(doc, &self.obj)?,
            },
            _ => return None,
        };
        Some(Element {
            frame,
            color,
            width,
            doc_page: self.doc_page(),
            content,
            binding: self.binding(),
            replaces: None,
        })
    }

    fn binding(&self) -> Binding {
        Binding {
            start: self.anchor(BINDING_START, BINDING_START_X, BINDING_START_Y),
            end: self.anchor(BINDING_END, BINDING_END_X, BINDING_END_Y),
            centred_in: self.text(BINDING_CENTRED_IN).map(ElementId::stored),
        }
    }

    fn anchor(&self, target: &str, x: &str, y: &str) -> Option<Anchor> {
        let anchor = Anchor {
            target: ElementId::stored(self.text(target)?),
            x: self.number(x)?,
            y: self.number(y)?,
        };
        anchor_fits(&anchor).then_some(anchor)
    }
}
