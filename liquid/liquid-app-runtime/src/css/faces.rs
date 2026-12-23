use super::font_face::{Descriptors, NORMAL_WEIGHT};
use super::installed;
use super::value::Metrics;
use crate::font::unpack;
use read_fonts::{
    FontRef, TableProvider,
    types::{Fixed, Tag},
};
use serde_json::{Value as Json, json};

const BOLD: f64 = 600.0;
pub const LEAN: f64 = 14.0;
const SPACE: u32 = 0x20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub zero: f64,
    pub ex: f64,
    pub cap: f64,
    pub wide: f64,
    pub ascent: f64,
    pub descent: f64,
    pub gap: f64,
    pub underline: f64,
    pub raise: f64,
    pub optical: bool,
}

const UNKNOWN: Face = Face {
    zero: 0.5,
    ex: 0.449,
    cap: 0.66,
    wide: 1.0,
    ascent: 0.75,
    descent: 0.25,
    gap: 0.0,
    underline: 0.049,
    raise: 0.15,
    optical: false,
};

impl Default for Face {
    fn default() -> Self {
        UNKNOWN
    }
}

impl Face {
    pub fn line(self, size: f64) -> f64 {
        let letters = (self.ascent * size).round() + (self.descent * size).round();
        letters + (self.raise * letters).round() + (self.gap * size).round()
    }

    pub fn sized(self, wish: Wish, size: f64) -> Self {
        match self.optical {
            true => installed::system(self, wish, size),
            false => self,
        }
    }

    pub fn metrics(self, em: f64, line: f64) -> Metrics {
        Metrics {
            em,
            ex: self.ex * em,
            zero: self.zero * em,
            cap: self.cap * em,
            wide: self.wide * em,
            line,
        }
    }

    fn adjusted(self, by: &Descriptors) -> Self {
        let scaled = |own: f64, given: Option<f64>| given.unwrap_or(own) * by.adjust;
        Self {
            zero: self.zero * by.adjust,
            ex: self.ex * by.adjust,
            cap: self.cap * by.adjust,
            wide: self.wide * by.adjust,
            ascent: scaled(self.ascent, by.ascent),
            descent: scaled(self.descent, by.descent),
            gap: scaled(self.gap, by.gap),
            underline: self.underline * by.adjust,
            raise: self.raise,
            optical: self.optical,
        }
    }
}

type Axes = [Option<[f64; 2]>; 3];

fn axes(font: &FontRef) -> Axes {
    let table = font.fvar().ok();
    let axes = table.as_ref().and_then(|table| table.axes().ok());
    [b"wght", b"wdth", b"slnt"].map(|tag| {
        let mut found = axes.iter().flat_map(|axes| axes.iter());
        let axis = found.find(|axis| axis.axis_tag() == Tag::new(tag))?;
        let ends = [axis.min_value(), axis.max_value()].map(Fixed::to_f64);
        Some(match tag {
            b"slnt" => [-ends[1], -ends[0]],
            _ => ends,
        })
        .filter(|[low, high]| low <= high)
    })
}

fn measured(bytes: &[u8]) -> Option<(Face, Axes)> {
    let bytes = unpack::sfnt(bytes).ok()?;
    let font = FontRef::new(&bytes).ok()?;
    let units = f64::from(font.head().ok()?.units_per_em());
    let share = |high: f64| (high / units).clamp(0.0, 10.0);
    let glyph = |letter: char| font.cmap().ok()?.map_codepoint(letter);
    let advance = |letter: char| font.hmtx().ok()?.advance(glyph(letter)?);
    let (zero, wide) = (advance('0'), advance('水').filter(|wide| *wide > 0));
    let cap = font.os2().ok().and_then(|shape| shape.s_cap_height());
    let written = font.os2().ok().and_then(|shape| shape.sx_height());
    let drawn = || {
        let shape = font
            .loca(None)
            .ok()?
            .get_glyf(glyph('x')?, &font.glyf().ok()?);
        Some(shape.ok()??.y_max())
    };
    let ex = drawn().or(written).filter(|high| *high > 0);
    let line = font.post().ok().map(|post| post.underline_thickness());
    let lines = font.hhea().ok()?;
    let [up, down, gap] = [lines.ascender(), lines.descender(), lines.line_gap()]
        .map(|part| f64::from(part.to_i16()));
    let face = Face {
        zero: zero.map_or(UNKNOWN.zero, |wide| share(wide.into())),
        ex: ex.map_or(UNKNOWN.ex, |high| share(high.into())),
        cap: cap
            .filter(|high| *high > 0)
            .map_or(share(up), |high| share(high.into())),
        wide: wide.map_or(UNKNOWN.wide, |wide| share(wide.into())),
        ascent: share(up),
        descent: share(-down),
        gap: share(gap),
        underline: line.map_or(UNKNOWN.underline, |high| share(high.to_i16().into())),
        raise: 0.0,
        optical: false,
    };
    (units > 0.0).then(|| (face, axes(&font)))
}

#[derive(Clone, Copy, Debug)]
pub struct Wish {
    pub weight: f64,
    pub stretch: f64,
    pub lean: f64,
    pub bolds: bool,
    pub leans: bool,
}

impl Default for Wish {
    fn default() -> Self {
        Self {
            weight: NORMAL_WEIGHT,
            stretch: 100.0,
            lean: 0.0,
            bolds: true,
            leans: true,
        }
    }
}

impl Wish {
    pub fn of<'v>(values: impl Fn(&str) -> Option<&'v Json>) -> Self {
        let usual = Self::default();
        let number = |name: &str| values(name).and_then(Json::as_f64);
        let made = |name: &str| values(name).is_none_or(|value| value != "none");
        Self {
            weight: number("font-weight").unwrap_or(usual.weight),
            stretch: number("font-stretch").unwrap_or(usual.stretch),
            lean: number("font-style").unwrap_or(usual.lean),
            bolds: made("font-synthesis-weight"),
            leans: made("font-synthesis-style"),
        }
    }
}

fn miss([low, high]: [f64; 2], wanted: f64, lower_first: bool) -> (u8, f64) {
    if (low..=high).contains(&wanted) {
        (0, 0.0)
    } else if high < wanted {
        (2 - u8::from(lower_first), wanted - high)
    } else {
        (1 + u8::from(lower_first), low - wanted)
    }
}

fn weight_miss(range: [f64; 2], wanted: f64) -> (u8, f64) {
    let middle = (400.0..=500.0).contains(&wanted);
    if middle && range[0] > wanted && range[0] <= 500.0 {
        return (1, range[0] - wanted);
    }
    let (rank, far) = miss(range, wanted, wanted <= 500.0);
    (rank + u8::from(middle && rank > 0), far)
}

#[derive(Debug)]
struct Own {
    index: usize,
    by: Descriptors,
    face: Option<Face>,
    axes: Axes,
}

impl Own {
    fn declared(&self) -> [[f64; 2]; 3] {
        let by = &self.by;
        [
            by.weight.unwrap_or([NORMAL_WEIGHT; 2]),
            by.stretch.unwrap_or([100.0; 2]),
            by.lean.unwrap_or([0.0; 2]),
        ]
    }

    fn reach(&self) -> [[f64; 2]; 3] {
        let given = [self.by.weight, self.by.stretch, self.by.lean];
        let usual = self.declared();
        [0, 1, 2].map(|at| given[at].or(self.axes[at]).unwrap_or(usual[at]))
    }
}

#[derive(Debug, Default)]
pub struct Faces(Vec<Own>);

impl Faces {
    pub fn learn(&mut self, index: usize, by: Descriptors, bytes: Option<&[u8]>) {
        let found = match (&by.local, bytes) {
            (_, Some(bytes)) => measured(bytes),
            (Some((family, weight, leaning)), _) => {
                installed::face(family, f64::from(*weight), *leaning).map(|face| (face, [None; 3]))
            }
            _ => None,
        };
        let (face, axes) = found.unzip();
        self.0.push(Own {
            index,
            face: face.map(|face: Face| face.adjusted(&by)),
            by,
            axes: axes.unwrap_or_default(),
        });
    }

    fn chosen(&self, family: &str, wish: Wish, ranks: &[Option<u32>]) -> Vec<&Own> {
        let own = self.0.iter().rev();
        let mut own: Vec<_> = own
            .filter(|own| own.by.family.eq_ignore_ascii_case(family) && ranks[own.index].is_some())
            .collect();
        own.sort_by_key(|own| std::cmp::Reverse(ranks[own.index]));
        let rank = |own: &Own| {
            let [weight, stretch, lean] = own.declared();
            [
                miss(stretch, wish.stretch, wish.stretch <= 100.0),
                miss(lean, wish.lean, wish.lean < LEAN),
                weight_miss(weight, wish.weight),
            ]
        };
        let order = |one: &[(u8, f64); 3], other: &[(u8, f64); 3]| {
            let pairs = one.iter().zip(other);
            pairs.fold(std::cmp::Ordering::Equal, |held, (one, other)| {
                held.then(one.0.cmp(&other.0))
                    .then(one.1.total_cmp(&other.1))
            })
        };
        let best = own.iter().map(|own| rank(own)).min_by(order);
        let fits = |own: &&&Own| best.is_some_and(|best| order(&rank(own), &best).is_eq());
        own.iter().filter(fits).copied().collect()
    }

    pub fn find(
        &self,
        families: Option<&Json>,
        wish: Wish,
        ranks: &[Option<u32>],
    ) -> (Face, Option<Json>) {
        let families = families.and_then(Json::as_array).into_iter().flatten();
        let (mut first, mut own, mut list) = (None, false, Vec::new());
        for family in families.filter_map(Json::as_str) {
            let chosen = self.chosen(family, wish, ranks);
            if chosen.is_empty() {
                first = first.or_else(|| installed::face(family, wish.weight, wish.lean >= LEAN));
                list.push(json!(family));
                continue;
            }
            own = true;
            let plain = chosen.iter().find(|own| own.by.covers(SPACE));
            first = first.or(plain.and_then(|own| own.face));
            let [weight, stretch, lean] = chosen[0].reach();
            let clamped = |[low, high]: [f64; 2], wanted: f64| wanted.clamp(low, high);
            list.push(json!([
                chosen.iter().map(|own| own.index).collect::<Vec<_>>(),
                clamped(weight, wish.weight),
                clamped(stretch, wish.stretch),
                clamped(lean, wish.lean),
                wish.bolds && wish.weight >= BOLD && weight[1] < BOLD,
                wish.leans && wish.lean >= LEAN && lean[1] < LEAN,
            ]));
        }
        (first.unwrap_or(UNKNOWN), own.then(|| json!(list)))
    }
}
