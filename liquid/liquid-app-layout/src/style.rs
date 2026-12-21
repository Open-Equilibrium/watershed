use serde_json::{Map, Value};
use taffy::prelude::*;
use taffy::{
    CalcHandle, GridTemplateRepetition, LengthPercentageAuto, MaxTrackSizingFunction,
    MinTrackSizingFunction, Overflow, Point, RepetitionCount, TrackSizingFunction,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Linear(f32, f32),
    Min(Vec<Expr>),
    Max(Vec<Expr>),
    Sum(Vec<Expr>),
}

impl Expr {
    fn read(value: &Value) -> Option<Self> {
        if let Some(px) = value.as_f64() {
            return Some(Self::Linear(px as f32, 0.0));
        }
        if let Some([px, share]) = value.as_array().map(Vec::as_slice) {
            return Some(Self::Linear(
                px.as_f64()? as f32,
                share.as_f64()? as f32 / 100.0,
            ));
        }
        let (name, args) = value.as_object()?.iter().next()?;
        let args = args
            .as_array()?
            .iter()
            .map(Self::read)
            .collect::<Option<_>>()?;
        match name.as_str() {
            "min" => Some(Self::Min(args)),
            "max" => Some(Self::Max(args)),
            "sum" => Some(Self::Sum(args)),
            _ => None,
        }
    }

    pub fn resolve(&self, basis: f32) -> f32 {
        let all = |args: &[Self]| {
            args.iter()
                .map(|arg| arg.resolve(basis))
                .collect::<Vec<_>>()
        };
        match self {
            Self::Linear(px, share) => px + share * basis,
            Self::Min(args) => all(args).into_iter().fold(f32::INFINITY, f32::min),
            Self::Max(args) => all(args).into_iter().fold(f32::NEG_INFINITY, f32::max),
            Self::Sum(args) => all(args).into_iter().sum(),
        }
    }
}

enum Length {
    Px(f32),
    Share(f32),
    Calc(CalcHandle),
}

pub struct Reader<'a> {
    pub calcs: &'a mut Vec<Expr>,
    pub style: &'a Map<String, Value>,
}

impl Reader<'_> {
    fn text(&self, name: &str) -> &str {
        self.style.get(name).and_then(Value::as_str).unwrap_or("")
    }

    fn number(&self, name: &str, fallback: f32) -> f32 {
        let number = self.style.get(name).and_then(Value::as_f64);
        number.map_or(fallback, |number| number as f32)
    }

    fn length(&mut self, value: &Value) -> Option<Length> {
        Some(match Expr::read(value)? {
            Expr::Linear(px, 0.0) => Length::Px(px),
            Expr::Linear(0.0, share) => Length::Share(share),
            expr => {
                let known = self.calcs.iter().position(|held| *held == expr);
                let index = known.unwrap_or_else(|| {
                    self.calcs.push(expr);
                    self.calcs.len() - 1
                });
                Length::Calc(CalcHandle::from_bits((index as u64 + 1) << 3))
            }
        })
    }

    fn fixed(&mut self, name: &str) -> LengthPercentage {
        let value = self.style.get(name).cloned();
        match value.and_then(|value| self.length(&value)) {
            Some(Length::Px(px)) => LengthPercentage::length(px),
            Some(Length::Share(share)) => LengthPercentage::percent(share),
            Some(Length::Calc(handle)) => LengthPercentage::calc(handle),
            None => LengthPercentage::length(0.0),
        }
    }

    fn auto(&mut self, name: &str, fallback: LengthPercentageAuto) -> LengthPercentageAuto {
        let Some(value) = self.style.get(name).cloned() else {
            return fallback;
        };
        match self.length(&value) {
            Some(Length::Px(px)) => LengthPercentageAuto::length(px),
            Some(Length::Share(share)) => LengthPercentageAuto::percent(share),
            Some(Length::Calc(handle)) => LengthPercentageAuto::calc(handle),
            None => LengthPercentageAuto::auto(),
        }
    }

    fn dimension(&mut self, name: &str) -> Dimension {
        let Some(value) = self.style.get(name).cloned() else {
            return Dimension::auto();
        };
        match value.as_str() {
            Some("min-content") => return Dimension::min_content(),
            Some("max-content") => return Dimension::max_content(),
            Some("fit-content") => return Dimension::fit_content(),
            Some("content") => return Dimension::content(),
            Some(_) => return Dimension::auto(),
            None => {}
        }
        match self.length(&value) {
            Some(Length::Px(px)) => Dimension::length(px),
            Some(Length::Share(share)) => Dimension::percent(share),
            Some(Length::Calc(handle)) => Dimension::calc(handle),
            None => Dimension::auto(),
        }
    }

    fn sides(&mut self, prefix: &str, suffix: &str) -> Rect<LengthPercentage> {
        let mut side = |edge: &str| self.fixed(&format!("{prefix}-{edge}{suffix}"));
        Rect {
            left: side("left"),
            right: side("right"),
            top: side("top"),
            bottom: side("bottom"),
        }
    }

    fn track(&mut self, value: &Value) -> TrackSizingFunction {
        if let Some(both) = value["minmax"].as_array() {
            let min = self.track(&both[0]).min;
            let max = self.track(&both[1]).max;
            return taffy::MinMax { min, max };
        }
        if let Some(share) = value["fr"].as_f64() {
            return fr(share as f32);
        }
        if !value["fit"].is_null() {
            let limit = value["fit"].clone();
            let max = match self.length(&limit) {
                Some(Length::Px(px)) => MaxTrackSizingFunction::fit_content_px(px),
                Some(Length::Share(share)) => MaxTrackSizingFunction::fit_content_percent(share),
                Some(Length::Calc(handle)) => MaxTrackSizingFunction::fit_content_calc(handle),
                None => MaxTrackSizingFunction::auto(),
            };
            let min = MinTrackSizingFunction::auto();
            return taffy::MinMax { min, max };
        }
        match value.as_str() {
            Some("min-content") => return min_content(),
            Some("max-content") => return max_content(),
            Some(_) => return auto(),
            None => {}
        }
        match self.length(value) {
            Some(Length::Px(px)) => length(px),
            Some(Length::Share(share)) => percent(share),
            Some(Length::Calc(handle)) => taffy::MinMax {
                min: MinTrackSizingFunction::calc(handle),
                max: MaxTrackSizingFunction::calc(handle),
            },
            None => auto(),
        }
    }

    fn tracks(&mut self, name: &str) -> Vec<TrackSizingFunction> {
        let list = self.style.get(name).and_then(Value::as_array).cloned();
        list.iter()
            .flatten()
            .map(|track| self.track(track))
            .collect()
    }

    fn template(&mut self, name: &str) -> (Vec<GridTemplateComponent<String>>, Vec<Vec<String>>) {
        let list = self.style.get(name).and_then(Value::as_array).cloned();
        let (mut tracks, mut names) = (Vec::new(), vec![Vec::new()]);
        for entry in list.into_iter().flatten() {
            if let Some(name) = entry["line"].as_str() {
                if let Some(last) = names.last_mut() {
                    last.push(name.to_owned());
                }
                continue;
            }
            let component = match entry.get("repeat") {
                Some(count) => {
                    let count = match count.as_str() {
                        Some("auto-fit") => RepetitionCount::AutoFit,
                        Some(_) => RepetitionCount::AutoFill,
                        None => RepetitionCount::Count(count.as_u64().unwrap_or(1) as u16),
                    };
                    let inner = entry["tracks"].as_array().cloned().unwrap_or_default();
                    let tracks = inner.iter().map(|track| self.track(track)).collect();
                    let line_names = Vec::new();
                    GridTemplateComponent::Repeat(GridTemplateRepetition {
                        count,
                        tracks,
                        line_names,
                    })
                }
                None => GridTemplateComponent::Single(self.track(&entry)),
            };
            tracks.push(component);
            names.push(Vec::new());
        }
        (tracks, names)
    }

    fn placement(&self, name: &str) -> GridPlacement<String> {
        match self.style.get(name) {
            Some(Value::Number(line)) => {
                GridPlacement::Line((line.as_i64().unwrap_or(1) as i16).into())
            }
            Some(Value::String(line)) if line != "auto" => {
                GridPlacement::NamedLine(line.clone(), 1)
            }
            Some(Value::Object(span)) => {
                GridPlacement::Span(span["span"].as_u64().unwrap_or(1) as u16)
            }
            _ => GridPlacement::Auto,
        }
    }

    fn items(&self, name: &str) -> Option<AlignItems> {
        Some(match self.text(name) {
            "start" | "left" | "self-start" => AlignItems::START,
            "end" | "right" | "self-end" => AlignItems::END,
            "flex-start" => AlignItems::FLEX_START,
            "flex-end" => AlignItems::FLEX_END,
            "center" => AlignItems::CENTER,
            "baseline" => AlignItems::BASELINE,
            "stretch" => AlignItems::STRETCH,
            _ => return None,
        })
    }

    fn content(&self, name: &str) -> AlignContent {
        match self.text(name) {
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
        }
    }

    fn overflow(&self, name: &str) -> Overflow {
        match self.text(name) {
            "hidden" | "auto" | "scroll" => Overflow::Hidden,
            "clip" => Overflow::Clip,
            _ => Overflow::Visible,
        }
    }

    pub fn read(&mut self) -> Style {
        let (rows, row_names) = self.template("grid-template-rows");
        let (columns, column_names) = self.template("grid-template-columns");
        let areas = self.style.get("grid-template-areas").and_then(areas);
        let auto_inset = LengthPercentageAuto::auto();
        let zero = LengthPercentageAuto::length(0.0);
        Style {
            display: match self.text("display") {
                "none" => Display::None,
                "flex" | "inline-flex" => Display::Flex,
                "grid" | "inline-grid" => Display::Grid,
                "inline-block" | "flow-root" => Display::FlowRoot,
                _ => Display::Block,
            },
            item_is_replaced: self.style.contains_key("replaced"),
            box_sizing: match self.text("box-sizing") {
                "border-box" => BoxSizing::BorderBox,
                _ => BoxSizing::ContentBox,
            },
            overflow: Point {
                x: self.overflow("overflow-x"),
                y: self.overflow("overflow-y"),
            },
            position: match self.text("position") {
                "relative" => Position::Relative,
                "absolute" => Position::Absolute,
                "fixed" => Position::Fixed,
                "sticky" => Position::Sticky,
                _ => Position::Static,
            },
            inset: Rect {
                left: self.auto("left", auto_inset),
                right: self.auto("right", auto_inset),
                top: self.auto("top", auto_inset),
                bottom: self.auto("bottom", auto_inset),
            },
            size: Size {
                width: self.dimension("width"),
                height: self.dimension("height"),
            },
            min_size: Size {
                width: self.auto("min-width", auto_inset),
                height: self.auto("min-height", auto_inset),
            },
            max_size: Size {
                width: self.auto("max-width", auto_inset),
                height: self.auto("max-height", auto_inset),
            },
            aspect_ratio: self
                .style
                .get("aspect-ratio")
                .and_then(Value::as_f64)
                .map(|ratio| ratio as f32),
            margin: Rect {
                left: self.auto("margin-left", zero),
                right: self.auto("margin-right", zero),
                top: self.auto("margin-top", zero),
                bottom: self.auto("margin-bottom", zero),
            },
            padding: self.sides("padding", ""),
            border: self.sides("border", "-width"),
            align_items: self.items("align-items").unwrap_or(AlignItems::NORMAL),
            align_self: self.items("align-self"),
            justify_items: self.items("justify-items").unwrap_or(AlignItems::NORMAL),
            justify_self: self.items("justify-self"),
            align_content: self.content("align-content"),
            justify_content: self.content("justify-content"),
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
            flex_grow: self.number("flex-grow", 0.0),
            flex_shrink: self.number("flex-shrink", 1.0),
            grid_template_rows: rows,
            grid_template_columns: columns,
            grid_template_row_names: row_names,
            grid_template_column_names: column_names,
            grid_template_areas: areas,
            grid_auto_rows: self.tracks("grid-auto-rows"),
            grid_auto_columns: self.tracks("grid-auto-columns"),
            grid_auto_flow: match self.text("grid-auto-flow") {
                "column" => GridAutoFlow::Column,
                "row dense" | "dense" => GridAutoFlow::RowDense,
                "column dense" => GridAutoFlow::ColumnDense,
                _ => GridAutoFlow::Row,
            },
            grid_row: Line {
                start: self.placement("grid-row-start"),
                end: self.placement("grid-row-end"),
            },
            grid_column: Line {
                start: self.placement("grid-column-start"),
                end: self.placement("grid-column-end"),
            },
            ..Style::DEFAULT
        }
    }
}

fn areas(value: &Value) -> Option<taffy::GridTemplateAreas<String>> {
    let rows = value.as_array()?;
    let mut areas: Vec<taffy::GridTemplateArea<String>> = Vec::new();
    let mut columns = 0;
    for (row, cells) in rows.iter().enumerate() {
        let cells = cells.as_array()?;
        columns = columns.max(cells.len());
        for (column, cell) in cells.iter().enumerate() {
            let name = cell.as_str()?;
            if name == "." {
                continue;
            }
            let (row, column) = (row as u16 + 1, column as u16 + 1);
            match areas.iter_mut().find(|area| area.name == name) {
                Some(area) => {
                    area.row_end = area.row_end.max(row + 1);
                    area.column_end = area.column_end.max(column + 1);
                }
                None => areas.push(taffy::GridTemplateArea {
                    name: name.to_owned(),
                    row_start: row,
                    row_end: row + 1,
                    column_start: column,
                    column_end: column + 1,
                }),
            }
        }
    }
    Some(taffy::GridTemplateAreas {
        areas,
        row_count: rows.len() as u16,
        column_count: columns as u16,
    })
}
