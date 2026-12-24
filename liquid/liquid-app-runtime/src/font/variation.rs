use super::{Outcome, damaged, rebuild::NAMED};
use read_fonts::{
    FontRef, TableProvider,
    tables::gvar::{GlyphDelta as Moved, Gvar as Stored},
    tables::variations::TupleVariation,
    types::{GlyphId, Tag},
};
use write_fonts::{
    FontBuilder,
    from_obj::ToOwnedTable,
    tables::{
        avar::Avar,
        fvar::Fvar,
        glyf::Glyph,
        gvar::{GlyphDelta, GlyphDeltas, GlyphVariations, Gvar},
        stat::{AxisValue, Stat},
        variations::Tent,
    },
};

const MAX_AXES: usize = 16;
const PHANTOMS: usize = 4;

pub fn rebuild(font: &FontRef, glyphs: &[Glyph], out: &mut FontBuilder) -> Outcome<()> {
    let has = |tag: &[u8; 4]| font.table_data(Tag::new(tag)).is_some();
    if !has(b"fvar") || !has(b"gvar") {
        return Ok(());
    }
    let write = |error| format!("its variable weights cannot be rebuilt: {error}");
    let mut fvar: Fvar = font.fvar().map_err(damaged("fvar"))?.to_owned_table();
    fvar.axis_instance_arrays.instances.clear();
    let axes = &mut fvar.axis_instance_arrays.axes;
    let count = axes.len();
    let ordered = axes
        .iter()
        .all(|axis| axis.min_value <= axis.default_value && axis.default_value <= axis.max_value);
    if !(1..=MAX_AXES).contains(&count) || !ordered || !axes.iter().all(|axis| tag(axis.axis_tag)) {
        return Err("its fvar table names wrong axes".into());
    }
    for axis in axes {
        axis.axis_name_id = NAMED;
    }
    out.add_table(&fvar).map_err(write)?;
    if has(b"avar") {
        let avar: Avar = font.avar().map_err(damaged("avar"))?.to_owned_table();
        if avar.axis_segment_maps.len() != count {
            return Err("its avar table names wrong axes".into());
        }
        out.add_table(&avar).map_err(write)?;
    }
    if has(b"STAT") {
        let stat = font.stat().map_err(damaged("STAT"))?.to_owned_table();
        out.add_table(&styles(stat)?).map_err(write)?;
    }
    let gvar = font.gvar().map_err(damaged("gvar"))?;
    if usize::from(gvar.axis_count()) != count {
        return Err("its gvar table names wrong axes".into());
    }
    let moved = (0..).zip(glyphs).map(|(gid, glyph)| {
        let gid = GlyphId::new(gid);
        Ok(GlyphVariations::new(gid, tuples(&gvar, gid, glyph, count)?))
    });
    let gvar = Gvar::new(moved.collect::<Outcome<_>>()?, count as u16)
        .map_err(|error| format!("its variable weights cannot be rebuilt: {error}"))?;
    out.add_table(&gvar).map_err(write)?;
    Ok(())
}

fn tag(tag: Tag) -> bool {
    let letters = tag.to_be_bytes();
    letters[0].is_ascii_alphabetic() && letters.iter().all(|letter| (0x20..0x7f).contains(letter))
}

fn styles(mut stat: Stat) -> Outcome<Stat> {
    if !stat.design_axes.iter().all(|axis| tag(axis.axis_tag)) {
        return Err("its STAT table names wrong axes".into());
    }
    for axis in stat.design_axes.iter_mut() {
        axis.axis_name_id = NAMED;
    }
    for value in stat.offset_to_axis_values.as_mut().into_iter().flatten() {
        match value.as_mut() {
            AxisValue::Format1(value) => value.value_name_id = NAMED,
            AxisValue::Format2(value) => value.value_name_id = NAMED,
            AxisValue::Format3(value) => value.value_name_id = NAMED,
            AxisValue::Format4(value) => value.value_name_id = NAMED,
        }
    }
    stat.elided_fallback_name_id = Some(NAMED);
    Ok(stat)
}

struct Shape {
    points: Vec<(i16, i16)>,
    ends: Vec<usize>,
}

fn shape(glyph: &Glyph) -> Shape {
    let (mut points, mut ends) = (Vec::new(), Vec::new());
    match glyph {
        Glyph::Simple(simple) => {
            for contour in &simple.contours {
                points.extend(contour.iter().map(|point| (point.x, point.y)));
                ends.push(points.len());
            }
        }
        Glyph::Composite(composite) => points.resize(composite.components().len(), (0, 0)),
        Glyph::Empty => {}
    }
    Shape { points, ends }
}

fn tuples(gvar: &Stored, gid: GlyphId, glyph: &Glyph, axes: usize) -> Outcome<Vec<GlyphDeltas>> {
    let data = gvar.glyph_variation_data(gid).map_err(damaged("gvar"))?;
    let shape = shape(glyph);
    let stored = data.iter().flat_map(|data| data.tuples());
    stored
        .map(|tuple| {
            let tents = (0..axes).map(|axis| tent(&tuple, axis));
            let tents = tents
                .collect::<Option<Vec<_>>>()
                .ok_or("its gvar table names wrong axes")?;
            Ok(GlyphDeltas::new(tents, deltas(&tuple, &shape)?))
        })
        .collect()
}

fn tent(tuple: &TupleVariation<Moved>, axis: usize) -> Option<Tent> {
    let between = match (tuple.intermediate_start(), tuple.intermediate_end()) {
        (Some(start), Some(end)) => Some((start.get(axis)?, end.get(axis)?)),
        _ => None,
    };
    Some(Tent::new(tuple.peak().get(axis)?, between))
}

fn deltas(tuple: &TupleVariation<Moved>, shape: &Shape) -> Outcome<Vec<GlyphDelta>> {
    let mut given = vec![None; shape.points.len() + PHANTOMS];
    for delta in tuple.deltas() {
        let slot = given
            .get_mut(usize::from(delta.position))
            .ok_or("its gvar table moves a point that does not exist")?;
        let whole = |value: i32| i16::try_from(value).map_err(|_| "its gvar table moves too far");
        *slot = Some((whole(delta.x_delta)?, whole(delta.y_delta)?));
    }
    if tuple.has_deltas_for_all_points() && given.contains(&None) {
        return Err("its gvar table ends early".into());
    }
    let full = given.iter().map(|delta| match *delta {
        Some((x, y)) => GlyphDelta::required(x, y),
        None => GlyphDelta::optional(0, 0),
    });
    let mut full: Vec<GlyphDelta> = full.collect();
    let mut first = 0;
    for &last in &shape.ends {
        between(&given, &shape.points, first..last, &mut full);
        first = last;
    }
    Ok(full)
}

fn between(
    given: &[Option<(i16, i16)>],
    points: &[(i16, i16)],
    contour: std::ops::Range<usize>,
    full: &mut [GlyphDelta],
) {
    let known: Vec<_> = contour
        .clone()
        .filter_map(|point| Some((point, points[point], given[point]?)))
        .collect();
    let mut next = 0;
    for point in contour.filter(|_| !known.is_empty()) {
        while next < known.len() && known[next].0 < point {
            next += 1;
        }
        if given[point].is_some() {
            continue;
        }
        let (_, a, by) = known[(next + known.len() - 1) % known.len()];
        let (_, b, to) = known[next % known.len()];
        let here = points[point];
        full[point] = GlyphDelta::optional(
            inferred(here.0, (a.0, by.0), (b.0, to.0)),
            inferred(here.1, (a.1, by.1), (b.1, to.1)),
        );
    }
}

fn inferred(here: i16, a: (i16, i16), b: (i16, i16)) -> i16 {
    if a.0 == b.0 {
        return if a.1 == b.1 { a.1 } else { 0 };
    }
    let (low, high) = if a.0 < b.0 { (a, b) } else { (b, a) };
    if here <= low.0 {
        return low.1;
    }
    if here >= high.0 {
        return high.1;
    }
    let [here, from, to, start, end] = [here, low.0, high.0, low.1, high.1].map(f64::from);
    (start + (here - from) / (to - from) * (end - start)).round() as i16
}
