use crate::grid;
use crate::length::Calcs;
use serde_json::{Map, Value};
use taffy::prelude::*;
use taffy::{Clear, Direction, Float, LengthPercentageAuto, Overflow, Point};

const MAX_FACTOR: f64 = 1e24;

struct Reader<'a> {
    calcs: Calcs,
    style: &'a Map<String, Value>,
}

pub fn read(owner: usize, style: &Map<String, Value>) -> (Style, Calcs) {
    let calcs = Calcs::of(owner);
    let mut reader = Reader { calcs, style };
    (reader.read(), reader.calcs)
}

pub fn taken<'a>(style: &'a Map<String, Value>, ends: [&str; 2]) -> Vec<Option<&'a Value>> {
    let bordered = style
        .get("box-sizing")
        .is_some_and(|value| value == "border-box");
    let of = |end: &str| {
        let margin = Some(format!("margin-{end}"));
        let edges = [format!("padding-{end}"), format!("border-{end}-width")];
        let edges = edges.map(|name| (!bordered).then_some(name));
        [margin]
            .into_iter()
            .chain(edges)
            .flatten()
            .collect::<Vec<_>>()
    };
    let names = ends.into_iter().flat_map(of);
    names.map(|name| style.get(&name)).collect()
}

impl Reader<'_> {
    fn text(&self, name: &str) -> &str {
        self.style.get(name).and_then(Value::as_str).unwrap_or("")
    }

    fn across(&self, name: &str) -> &str {
        match (self.text(name), self.text("direction")) {
            ("left", "rtl") => "end",
            ("right", "rtl") => "start",
            (given, _) => given,
        }
    }

    fn factor(&self, name: &str, fallback: f32) -> f32 {
        let factor = self.style.get(name).and_then(Value::as_f64);
        factor.map_or(fallback, |factor| factor.clamp(0.0, MAX_FACTOR) as f32)
    }

    fn fixed(&mut self, name: &str) -> LengthPercentage {
        let value = self.style.get(name);
        value
            .and_then(|value| self.calcs.extent(value, LengthPercentage::calc))
            .unwrap_or(LengthPercentage::length(0.0))
    }

    fn auto(&mut self, name: &str, fallback: LengthPercentageAuto) -> LengthPercentageAuto {
        self.style.get(name).map_or(fallback, |value| {
            let length = self.calcs.length(value, LengthPercentageAuto::calc);
            length.unwrap_or(LengthPercentageAuto::auto())
        })
    }

    fn limit(&mut self, name: &str) -> LengthPercentageAuto {
        let value = self.style.get(name);
        value
            .and_then(|value| self.calcs.extent(value, LengthPercentageAuto::calc))
            .unwrap_or(LengthPercentageAuto::auto())
    }

    fn dimension(&mut self, name: &str) -> Dimension {
        match self.text(name) {
            "min-content" => return Dimension::min_content(),
            "max-content" => return Dimension::max_content(),
            "fit-content" => return Dimension::fit_content(),
            "content" => return Dimension::content(),
            "stretch" | "-webkit-fill-available" => return Dimension::stretch(),
            _ => {}
        }
        let value = self.style.get(name);
        value
            .and_then(|value| self.calcs.extent(value, Dimension::calc))
            .unwrap_or(Dimension::auto())
    }

    fn sides<T>(&mut self, mut side: impl FnMut(&mut Self, &str) -> T) -> Rect<T> {
        Rect {
            left: side(self, "left"),
            right: side(self, "right"),
            top: side(self, "top"),
            bottom: side(self, "bottom"),
        }
    }

    fn size(&mut self, prefix: &str) -> Size<LengthPercentageAuto> {
        Size {
            width: self.bound(&format!("{prefix}-width"), ["left", "right"]),
            height: self.bound(&format!("{prefix}-height"), ["top", "bottom"]),
        }
    }

    fn bound(&mut self, name: &str, ends: [&str; 2]) -> LengthPercentageAuto {
        if !matches!(self.text(name), "stretch" | "-webkit-fill-available") {
            return self.limit(name);
        }
        let taken = taken(self.style, ends);
        let filled = self.calcs.filled(&taken, LengthPercentageAuto::calc);
        filled.unwrap_or(LengthPercentageAuto::auto())
    }

    fn line(&self, axis: &str) -> Line<GridPlacement<String>> {
        Line {
            start: grid::placement(self.style, &format!("{axis}-start")),
            end: grid::placement(self.style, &format!("{axis}-end")),
        }
    }

    fn read(&mut self) -> Style {
        let (rows, row_names) = self.template("grid-template-rows");
        let (columns, column_names) = self.template("grid-template-columns");
        let (auto, zero) = (
            LengthPercentageAuto::auto(),
            LengthPercentageAuto::length(0.0),
        );
        Style {
            display: display(self.text("display")),
            direction: match self.text("direction") {
                "rtl" => Direction::Rtl,
                _ => Direction::Ltr,
            },
            item_is_replaced: self.style.contains_key("natural"),
            item_is_table: self.style.contains_key("table") || self.text("crosses") == "block",
            box_sizing: match self.text("box-sizing") {
                "border-box" => BoxSizing::BorderBox,
                _ => BoxSizing::ContentBox,
            },
            overflow: Point {
                x: overflow(self.text("overflow-x")),
                y: overflow(self.text("overflow-y")),
            },
            position: position(self.text("position")),
            float: match self.text("float") {
                "left" => Float::Left,
                "right" => Float::Right,
                _ => Float::None,
            },
            clear: match self.text("clear") {
                "left" => Clear::Left,
                "right" => Clear::Right,
                "both" => Clear::Both,
                _ => Clear::None,
            },
            inset: self.sides(|reader, side| reader.auto(side, auto)),
            size: Size {
                width: self.dimension("width"),
                height: self.dimension("height"),
            },
            min_size: self.size("min"),
            max_size: self.size("max"),
            margin: self.sides(|reader, side| reader.auto(&format!("margin-{side}"), zero)),
            padding: self.sides(|reader, side| reader.fixed(&format!("padding-{side}"))),
            border: self.sides(|reader, side| reader.fixed(&format!("border-{side}-width"))),
            align_items: items(self.text("align-items")).unwrap_or(AlignItems::NORMAL),
            align_self: items(self.text("align-self")),
            justify_items: items(self.across("justify-items")).unwrap_or(AlignItems::NORMAL),
            justify_self: items(self.across("justify-self")),
            align_content: match (self.style.contains_key("centers"), self.text("centers")) {
                (true, "safe") => AlignContent::SAFE_CENTER,
                (true, _) => AlignContent::CENTER,
                _ => content(self.text("align-content")),
            },
            justify_content: content(self.across("justify-content")),
            gap: Size {
                width: self.fixed("column-gap"),
                height: self.fixed("row-gap"),
            },
            flex_direction: match self.text("flex-direction") {
                "column" => FlexDirection::Column,
                "row-reverse" => FlexDirection::RowReverse,
                "column-reverse" => FlexDirection::ColumnReverse,
                _ => FlexDirection::Row,
            },
            flex_wrap: match self.text("flex-wrap") {
                "wrap" => FlexWrap::Wrap,
                "wrap-reverse" => FlexWrap::WrapReverse,
                _ => FlexWrap::NoWrap,
            },
            flex_basis: self.dimension("flex-basis"),
            flex_grow: self.factor("flex-grow", 0.0),
            flex_shrink: self.factor("flex-shrink", 1.0),
            grid_template_rows: rows,
            grid_template_columns: columns,
            grid_template_row_names: row_names,
            grid_template_column_names: column_names,
            grid_template_areas: grid::areas(self.style.get("grid-template-areas")),
            grid_auto_rows: grid::tracks(&mut self.calcs, self.style.get("grid-auto-rows")),
            grid_auto_columns: grid::tracks(&mut self.calcs, self.style.get("grid-auto-columns")),
            grid_auto_flow: match self.text("grid-auto-flow") {
                "column" => GridAutoFlow::Column,
                "row dense" | "dense" => GridAutoFlow::RowDense,
                "column dense" => GridAutoFlow::ColumnDense,
                _ => GridAutoFlow::Row,
            },
            grid_row: self.line("grid-row"),
            grid_column: self.line("grid-column"),
            ..Style::DEFAULT
        }
    }

    fn template(&mut self, name: &str) -> grid::Template {
        grid::template(&mut self.calcs, self.style.get(name))
    }
}

fn display(name: &str) -> Display {
    match name {
        "none" => Display::None,
        "flex" | "inline-flex" => Display::Flex,
        "grid" | "inline-grid" => Display::Grid,
        "inline-block" | "flow-root" => Display::FlowRoot,
        _ => Display::Block,
    }
}

fn position(name: &str) -> Position {
    match name {
        "relative" => Position::Relative,
        "absolute" => Position::Absolute,
        "fixed" => Position::Fixed,
        "sticky" => Position::Sticky,
        _ => Position::Static,
    }
}

fn overflow(name: &str) -> Overflow {
    match name {
        "hidden" | "auto" | "scroll" => Overflow::Hidden,
        "clip" => Overflow::Clip,
        _ => Overflow::Visible,
    }
}

fn guarded(name: &str) -> (&str, AlignmentSafety) {
    match name.split_once(' ') {
        Some(("safe", side)) => (side, AlignmentSafety::Safe),
        Some((_, side)) => (side, AlignmentSafety::Unsafe),
        None => (name, AlignmentSafety::Default),
    }
}

fn items(name: &str) -> Option<AlignItems> {
    let (name, safety) = guarded(name);
    let items = match name {
        "normal" => AlignItems::NORMAL,
        "start" | "left" | "self-start" => AlignItems::START,
        "end" | "right" | "self-end" => AlignItems::END,
        "flex-start" => AlignItems::FLEX_START,
        "flex-end" => AlignItems::FLEX_END,
        "center" | "anchor-center" => AlignItems::CENTER,
        "baseline" => AlignItems::BASELINE,
        "stretch" => AlignItems::STRETCH,
        _ => return None,
    };
    let keyword = items.keyword;
    Some(AlignItems { keyword, safety })
}

fn content(name: &str) -> AlignContent {
    let (name, safety) = guarded(name);
    let content = match name {
        "start" | "left" => AlignContent::START,
        "end" | "right" => AlignContent::END,
        "flex-start" => AlignContent::FLEX_START,
        "flex-end" => AlignContent::FLEX_END,
        "center" => AlignContent::CENTER,
        "stretch" => AlignContent::STRETCH,
        "space-between" => AlignContent::SPACE_BETWEEN,
        "space-around" => AlignContent::SPACE_AROUND,
        "space-evenly" => AlignContent::SPACE_EVENLY,
        _ => AlignContent::NORMAL,
    };
    let keyword = content.keyword;
    AlignContent { keyword, safety }
}
