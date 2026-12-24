use super::{Outcome, damaged};
use kurbo::{BezPath, CubicBez, PathEl, Point};
use read_fonts::{
    FontRef,
    model::glyph::outline::PathSink,
    ps::cff::CffFontRef,
    types::{GlyphId, Tag},
};
use std::collections::HashMap;
use write_fonts::tables::glyf::{Glyph, SimpleGlyph};

const TOLERANCE: f64 = 0.4;
const FURTHEST: f64 = 16_000.0;

#[derive(Default)]
struct Path {
    drawn: BezPath,
    open: bool,
}

impl PathSink for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.drawn.move_to(point(x, y));
        self.open = true;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.drawn.line_to(point(x, y));
    }

    fn quad_to(&mut self, ax: f32, ay: f32, x: f32, y: f32) {
        self.drawn.quad_to(point(ax, ay), point(x, y));
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.drawn
            .curve_to(point(ax, ay), point(bx, by), point(x, y));
    }

    fn close(&mut self) {
        if std::mem::take(&mut self.open) {
            self.drawn.close_path();
        }
    }
}

fn point(x: f32, y: f32) -> Point {
    Point::new(f64::from(x), f64::from(y))
}

pub fn glyphs(font: &FontRef, count: u16, units: u16) -> Outcome<Vec<Glyph>> {
    let data = font
        .table_data(Tag::new(b"CFF "))
        .ok_or("it holds no letters")?;
    let cff =
        CffFontRef::new_cff(data.as_bytes(), 0, Some(i32::from(units))).map_err(damaged("CFF"))?;
    if cff.num_glyphs() < u32::from(count) {
        return Err("letters are missing from its CFF table".into());
    }
    let mut parts = HashMap::new();
    let glyph = |gid| {
        let gid = GlyphId::new(gid);
        let index = cff.subfont_index(gid).ok_or("its CFF table is damaged")?;
        let part = match parts.entry(index) {
            std::collections::hash_map::Entry::Occupied(held) => held.into_mut(),
            std::collections::hash_map::Entry::Vacant(free) => {
                free.insert(cff.subfont(index, &[]).map_err(damaged("CFF"))?)
            }
        };
        let mut path = Path::default();
        cff.draw(part, gid, &[], None, &mut path)
            .map_err(damaged("CFF"))?;
        path.close();
        quadratic(&path.drawn)
    };
    (0..u32::from(count)).map(glyph).collect()
}

fn quadratic(path: &BezPath) -> Outcome<Glyph> {
    let mut quads = BezPath::new();
    let mut at = Point::ZERO;
    for element in path.elements() {
        if let PathEl::CurveTo(a, b, end) = *element {
            for (_, _, quad) in CubicBez::new(at, a, b, end).to_quads(TOLERANCE) {
                quads.quad_to(quad.p1, quad.p2);
            }
        } else {
            quads.push(*element);
        }
        at = element.end_point().unwrap_or(at);
    }
    let near = |point: Point| point.x.abs() <= FURTHEST && point.y.abs() <= FURTHEST;
    let fits = |element: &PathEl| match *element {
        PathEl::MoveTo(end) | PathEl::LineTo(end) => near(end),
        PathEl::QuadTo(a, end) => near(a) && near(end),
        PathEl::CurveTo(..) => false,
        PathEl::ClosePath => true,
    };
    if !quads.elements().iter().all(fits) {
        return Err("a letter's outline reaches too far".into());
    }
    if quads.is_empty() {
        return Ok(Glyph::Empty);
    }
    SimpleGlyph::from_bezpath(&quads)
        .map(Glyph::from)
        .map_err(|error| format!("a letter's outline cannot be converted: {error:?}"))
}
