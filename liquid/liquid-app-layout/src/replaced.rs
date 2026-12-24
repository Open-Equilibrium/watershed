use crate::length::number;
use crate::units::{cut, shared};
use serde_json::{Map, Value};
use taffy::prelude::*;
use taffy::style::BoxSizing;
use taffy::{CalcHandle, MaybeResolve, ResolveOrZero, SizingMode};

const DEFAULT_WIDTH: f32 = 300.0;
const DEFAULT_HEIGHT: f32 = 150.0;
const SAME: f32 = 1e-5;

#[derive(Clone, Copy, Debug)]
pub struct Natural {
    width: Option<f32>,
    height: Option<f32>,
    ratio: Option<f32>,
    own_ratio: bool,
    shares_width: bool,
    shares_most: bool,
    zoom: f32,
}

#[derive(Clone, Copy)]
struct Range {
    least: f32,
    most: f32,
}

impl Range {
    fn hold(self, px: f32) -> f32 {
        px.min(self.most).max(self.least)
    }
}

pub struct Ask {
    pub known: Size<Option<f32>>,
    pub parent: Size<Option<f32>>,
    pub room: AvailableSpace,
    pub around: Option<f32>,
    pub sizing: SizingMode,
    pub column: bool,
}

pub fn shares(style: &Map<String, Value>, name: &str) -> bool {
    let value = style.get(name);
    value.is_some_and(|value| value.is_array() || value.is_object())
}

impl Natural {
    pub fn read(style: &Map<String, Value>) -> Option<Self> {
        let given = style.get("natural")?.as_array()?;
        let positive = |index: usize| {
            let found = given.get(index).and_then(number);
            found.filter(|value| *value >= 0.0)
        };
        let ratio = |value: Option<f32>| value.filter(|value| *value > 0.0);
        let chosen = ratio(style.get("aspect-ratio").and_then(number));
        Some(Self {
            width: positive(0),
            height: positive(1),
            ratio: chosen.or(ratio(positive(2))),
            own_ratio: chosen.is_some(),
            shares_width: shares(style, "width"),
            shares_most: shares(style, "max-width"),
            zoom: ratio(positive(3)).unwrap_or(1.0),
        })
    }

    pub fn ratio(&self) -> Option<f32> {
        self.ratio
    }

    pub fn size(
        &self,
        style: &Style,
        ask: &Ask,
        calc: impl Fn(CalcHandle, f32) -> f32 + Copy,
    ) -> Size<f32> {
        let padding = style.padding.resolve_or_zero(ask.parent.width, calc);
        let border = style.border.resolve_or_zero(ask.parent.width, calc);
        let edges = (padding + border).sum_axes();
        let bordered = style.box_sizing == BoxSizing::BorderBox;
        let inner = |px: f32, edge: f32| if bordered { (px - edge).max(0.0) } else { px };
        let styled = ask.sizing == SizingMode::InherentSize;
        let squeezed = ask.room == AvailableSpace::MinContent && ask.parent.width.is_none();
        let set =
            |found: Option<f32>, edge: f32| found.filter(|_| styled).map(|px: f32| inner(px, edge));
        let limit = |found: Option<f32>, edge: f32, crosses: bool| {
            let found = found.filter(|_| styled || crosses);
            found.map(|px| inner(px, edge))
        };
        let size = style.size.maybe_resolve(ask.parent, calc);
        let least = style.min_size.maybe_resolve(ask.parent, calc);
        let most = style.max_size.maybe_resolve(ask.parent, calc);
        let share = (squeezed && self.shares_width).then_some(0.0);
        let cap = (squeezed && self.shares_most).then_some(0.0);
        let across = Range {
            least: limit(least.width, edges.width, ask.column).unwrap_or(0.0),
            most: limit(most.width.or(cap), edges.width, ask.column).unwrap_or(f32::INFINITY),
        };
        let down = Range {
            least: limit(least.height, edges.height, !ask.column).unwrap_or(0.0),
            most: limit(most.height, edges.height, !ask.column).unwrap_or(f32::INFINITY),
        };
        let known = |known: Option<f32>, edge: f32| known.map(|px| (px - edge).max(0.0));
        let width = set(size.width.or(share), edges.width).map(|px| across.hold(px));
        let height = set(size.height, edges.height).map(|px| down.hold(px));
        let width = known(ask.known.width, edges.width).or(width);
        let height = known(ask.known.height, edges.height).or(height);
        let margin = style.margin.resolve_or_zero(ask.parent.width, calc);
        let shared = self.shares_width && size.width.is_none();
        let stretched = match (ask.room, ask.parent.width.or(ask.around)) {
            (AvailableSpace::MaxContent, _) if shared => DEFAULT_WIDTH * self.zoom + edges.width,
            (AvailableSpace::Definite(room), _) => room,
            (AvailableSpace::MaxContent, Some(room)) => room - margin.horizontal_axis_sum(),
            _ => 0.0,
        };
        let stretched = (stretched - edges.width).max(0.0);
        let turned = if bordered && self.own_ratio {
            edges
        } else {
            Size::ZERO
        };
        let made = self.fitted(width, height, across, down, stretched, turned);
        Size {
            width: made.width + edges.width,
            height: made.height + edges.height,
        }
    }

    fn fitted(
        &self,
        width: Option<f32>,
        height: Option<f32>,
        across: Range,
        down: Range,
        stretched: f32,
        edges: Size<f32>,
    ) -> Size<f32> {
        let same = |width: f32, height: f32| {
            let ratio = self.ratio.filter(|_| !self.own_ratio && height > 0.0);
            ratio.is_some_and(|ratio| (width / height / ratio - 1.0).abs() < SAME)
        };
        let own =
            Option::zip(self.width, self.height).filter(|(width, height)| same(*width, *height));
        let tall = |width: f32, ratio: f32| match own {
            Some((whole, part)) => shared(width, part, whole),
            None => (cut((width + edges.width) / ratio) - edges.height).max(0.0),
        };
        let wide = |height: f32, ratio: f32| match own {
            Some((part, whole)) => shared(height, part, whole),
            None => (cut((height + edges.height) * ratio) - edges.width).max(0.0),
        };
        let unsized_width = DEFAULT_WIDTH * self.zoom;
        let unsized_height = DEFAULT_HEIGHT * self.zoom;
        match (width, height, self.ratio) {
            (Some(width), Some(height), _) => Size { width, height },
            (Some(width), None, ratio) => {
                let height = ratio.map(|ratio| tall(width, ratio));
                let height = height.or(self.height).unwrap_or(unsized_height);
                let height = down.hold(height);
                Size { width, height }
            }
            (None, Some(height), ratio) => {
                let width = ratio.map(|ratio| wide(height, ratio));
                let width = width.or(self.width).unwrap_or(unsized_width);
                let width = across.hold(width);
                Size { width, height }
            }
            (None, None, None) => Size {
                width: across.hold(self.width.unwrap_or(unsized_width)),
                height: down.hold(self.height.unwrap_or(unsized_height)),
            },
            (None, None, Some(ratio)) => {
                let from_height = self.height.map(|height| wide(height, ratio));
                let width = self.width.or(from_height).unwrap_or(stretched);
                let bound = |range: Range, edge: f32| Range {
                    least: range.least + edge,
                    most: range.most + edge,
                };
                let made = constrained(
                    width + edges.width,
                    tall(width, ratio) + edges.height,
                    bound(across, edges.width),
                    bound(down, edges.height),
                );
                made - edges
            }
        }
    }
}

fn constrained(width: f32, height: f32, across: Range, down: Range) -> Size<f32> {
    let (wide, tall) = (across.hold(width), down.hold(height));
    if width <= 0.0 || height <= 0.0 {
        return Size {
            width: wide,
            height: tall,
        };
    }
    let (by_width, by_height) = (wide / width, tall / height);
    let least = by_width.min(by_height);
    let most = by_width.max(by_height);
    let scale = match (least < 1.0, most > 1.0) {
        (true, true) => {
            return Size {
                width: wide,
                height: tall,
            };
        }
        (true, false) => least,
        (false, _) => most,
    };
    Size {
        width: across.hold(cut(width * scale)),
        height: down.hold(cut(height * scale)),
    }
}
