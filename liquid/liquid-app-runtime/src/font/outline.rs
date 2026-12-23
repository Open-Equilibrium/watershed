use super::{Outcome, damaged};
use read_fonts::{FontRef, TableProvider, tables::glyf::Glyph as Stored, types::GlyphId};
use write_fonts::{
    from_obj::ToOwnedTable,
    tables::glyf::{Anchor, CompositeGlyph, Contour, Glyph},
};

const MAX_POINTS: usize = 20_000;
const MAX_COMPONENTS: usize = 256;
const MAX_PARTS: usize = 1_024;
const MAX_DEPTH: u16 = 8;
const NESTED: &str = "a letter is built from parts nested too deeply";

pub fn glyphs(font: &FontRef, count: u16) -> Outcome<Vec<Glyph>> {
    let glyf = font.glyf().map_err(damaged("glyf"))?;
    let loca = font.loca(None).map_err(damaged("loca"))?;
    let glyph = |gid| match loca
        .get_glyf(GlyphId::new(gid), &glyf)
        .map_err(damaged("glyf"))?
    {
        Some(stored) => plain(&stored),
        None => Ok(Glyph::Empty),
    };
    (0..u32::from(count)).map(glyph).collect()
}

fn plain(stored: &Stored) -> Outcome<Glyph> {
    if let Stored::Simple(simple) = stored
        && simple.points().count() != simple.num_points()
    {
        return Err("a letter's outline ends early".into());
    }
    Ok(match stored.to_owned_table() {
        Glyph::Simple(mut simple) => {
            let cubic = |contour: &Contour| contour.iter().any(|point| point.cubic);
            if simple.contours.iter().any(cubic) {
                return Err("a letter uses a curve that TrueType does not have".into());
            }
            simple.instructions.clear();
            simple.recompute_bounding_box();
            simple.into()
        }
        Glyph::Composite(mut composite) => {
            composite.set_instructions(&[]);
            composite.into()
        }
        Glyph::Empty => Glyph::Empty,
    })
}

#[derive(Default)]
pub struct Most {
    pub points: u16,
    pub contours: u16,
    pub composite_points: u16,
    pub composite_contours: u16,
    pub components: u16,
    pub depth: u16,
}

#[derive(Clone, Copy, Default)]
struct Size {
    points: usize,
    contours: usize,
    parts: usize,
    depth: u16,
}

pub fn limits(glyphs: &[Glyph]) -> Outcome<Most> {
    let mut known = vec![None; glyphs.len()];
    let mut most = Most::default();
    let raise = |held: &mut u16, size: usize| *held = (*held).max(size as u16);
    for (gid, glyph) in glyphs.iter().enumerate() {
        let size = measured(glyphs, &mut known, gid, 0)?;
        if let Glyph::Composite(composite) = glyph {
            raise(&mut most.composite_points, size.points);
            raise(&mut most.composite_contours, size.contours);
            raise(&mut most.components, composite.components().len());
            most.depth = most.depth.max(size.depth);
        } else {
            raise(&mut most.points, size.points);
            raise(&mut most.contours, size.contours);
        }
    }
    Ok(most)
}

fn measured(glyphs: &[Glyph], known: &mut [Option<Size>], gid: usize, depth: u16) -> Outcome<Size> {
    if depth > MAX_DEPTH {
        return Err(NESTED.into());
    }
    if let Some(size) = known[gid] {
        return Ok(size);
    }
    let size = match &glyphs[gid] {
        Glyph::Empty => Size::default(),
        Glyph::Simple(simple) => Size {
            points: simple.contours.iter().map(|contour| contour.len()).sum(),
            contours: simple.contours.len(),
            ..Size::default()
        },
        Glyph::Composite(composite) => parts(glyphs, known, composite, depth)?,
    };
    if size.depth > MAX_DEPTH {
        return Err(NESTED.into());
    }
    if size.points > MAX_POINTS {
        return Err(format!("a letter has more than {MAX_POINTS} points"));
    }
    if size.parts > MAX_PARTS {
        return Err(format!(
            "a letter is drawn from more than {MAX_PARTS} parts"
        ));
    }
    known[gid] = Some(size);
    Ok(size)
}

fn parts(
    glyphs: &[Glyph],
    known: &mut [Option<Size>],
    composite: &CompositeGlyph,
    depth: u16,
) -> Outcome<Size> {
    if composite.components().len() > MAX_COMPONENTS {
        return Err(format!(
            "a letter is built from more than {MAX_COMPONENTS} parts"
        ));
    }
    let mut total = Size::default();
    for part in composite.components() {
        let child = part.glyph.to_u32() as usize;
        if child >= glyphs.len() {
            return Err("a letter uses a part that does not exist".into());
        }
        let size = measured(glyphs, known, child, depth + 1)?;
        if let Anchor::Point { base, component } = part.anchor
            && (usize::from(base) >= total.points || usize::from(component) >= size.points)
        {
            return Err("a letter's part hangs on a point that does not exist".into());
        }
        total.points += size.points;
        total.contours += size.contours;
        total.parts += size.parts + 1;
        total.depth = total.depth.max(size.depth + 1);
    }
    Ok(total)
}

pub fn mostly_blank(glyphs: &[Glyph], mapped: &[(char, GlyphId)]) -> bool {
    let shown = mapped
        .iter()
        .filter(|(character, _)| !character.is_whitespace());
    let blank = shown
        .clone()
        .filter(|(_, gid)| matches!(glyphs[gid.to_u32() as usize], Glyph::Empty));
    blank.count() * 2 > shown.count()
}
