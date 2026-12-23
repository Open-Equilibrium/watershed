use crate::Measures;
use read_fonts::{
    FontRef, TableProvider,
    types::{Fixed, Tag},
};

fn axes(font: &FontRef) -> [Option<[f64; 2]>; 3] {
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
    })
}

pub fn measured(sfnt: &[u8]) -> Option<Measures> {
    let font = FontRef::new(sfnt).ok()?;
    let units = f64::from(font.head().ok()?.units_per_em());
    if units == 0.0 {
        return None;
    }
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
    let above = |high: &i16| *high > 0;
    let ex = drawn().filter(above).or(written.filter(above));
    let line = font.post().ok().map(|post| post.underline_thickness());
    let lines = font.hhea().ok()?;
    let [up, down, gap] = [lines.ascender(), lines.descender(), lines.line_gap()]
        .map(|part| f64::from(part.to_i16()));
    Some(Measures {
        zero: zero.map_or(0.5, |wide| share(wide.into())),
        ex: ex.map_or(0.449, |high| share(high.into())),
        cap: cap
            .filter(|high| *high > 0)
            .map_or(share(up), |high| share(high.into())),
        wide: wide.map_or(1.0, |wide| share(wide.into())),
        ascent: share(up),
        descent: share(-down),
        gap: share(gap),
        underline: line.map_or(0.049, |high| share(high.to_i16().into())),
        axes: axes(&font),
    })
}
