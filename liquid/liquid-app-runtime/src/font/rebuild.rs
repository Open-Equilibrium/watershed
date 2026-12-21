use super::{Outcome, cff, characters, damaged, layout, outline, variation};
use crate::font_check::Dropped;
use read_fonts::{
    FontRef, TableProvider,
    tables::{head::MacStyle, os2::SelectionFlags},
    types::*,
};
use write_fonts::{
    FontBuilder,
    from_obj::ToOwnedTable,
    tables::{
        glyf::GlyfLocaBuilder,
        head::Head,
        hhea::Hhea,
        hmtx::{Hmtx, LongMetric},
        loca::LocaFormat,
        maxp::Maxp,
        name::{Name, NameRecord},
        os2::Os2,
        post::Post,
    },
};

pub const NAMED: NameId = NameId::new(256);
const NAMES: [(NameId, &str); 5] = [
    (NameId::new(1), "App font"),
    (NameId::new(2), "Regular"),
    (NameId::new(4), "App font"),
    (NameId::new(6), "AppFont"),
    (NAMED, "Style"),
];
const SMOOTH: &[u8] = &[0, 1, 0, 1, 0xff, 0xff, 0, 15];
const DROPPED: [(Dropped, &[&[u8; 4]]); 3] = [
    (Dropped::Colour, &[b"COLR", b"sbix", b"CBDT", b"SVG "]),
    (Dropped::Vertical, &[b"vmtx", b"VORG"]),
    (Dropped::Apple, &[b"morx", b"mort", b"kerx", b"trak"]),
];

pub fn rebuild(bytes: &[u8]) -> Outcome<(Vec<Dropped>, Vec<u8>)> {
    let font = FontRef::new(bytes).map_err(|error| format!("it is damaged: {error}"))?;
    let has = |tag: &[u8; 4]| font.table_data(Tag::new(tag)).is_some();
    let count = font.maxp().map_err(damaged("maxp"))?.num_glyphs();
    let mut head: Head = font.head().map_err(damaged("head"))?.to_owned_table();
    if count == 0 || !(16..=16384).contains(&head.units_per_em) {
        return Err("it has no glyphs or no usable size".into());
    }
    let coloured = DROPPED[0].1.iter().any(|tag| has(tag));
    let glyphs = match (has(b"glyf"), has(b"CFF ")) {
        (true, _) => outline::glyphs(&font, count)?,
        (_, true) => cff::glyphs(&font, count, head.units_per_em)?,
        _ if has(b"CFF2") => {
            return Err(
                "its letters are stored as CFF2; use the TrueType version of this font".into(),
            );
        }
        _ if coloured => return Err(coloured_only()),
        _ => return Err("it holds no letters".into()),
    };
    let most = outline::limits(&glyphs)?;
    let mapped = characters::mapped(&font, count)?;
    if coloured && outline::mostly_blank(&glyphs, &mapped) {
        return Err(coloured_only());
    }

    let mut out = FontBuilder::new();
    let write = |error| format!("it cannot be rebuilt: {error}");
    variation::rebuild(&font, &glyphs, &mut out)?;

    let metrics = font.hmtx().map_err(damaged("hmtx"))?;
    let widths = glyphs.iter().zip(0..).map(|(glyph, gid)| {
        let left = glyph.bbox().map_or(0, |bounds| bounds.x_min);
        LongMetric::new(metrics.advance(GlyphId::new(gid)).unwrap_or(0), left)
    });
    out.add_table(&Hmtx::new(widths.collect(), vec![]))
        .map_err(write)?;
    let mut hhea: Hhea = font.hhea().map_err(damaged("hhea"))?.to_owned_table();
    hhea.number_of_h_metrics = count;
    out.add_table(&hhea).map_err(write)?;

    let mut outlines = GlyfLocaBuilder::new();
    for glyph in &glyphs {
        outlines
            .add_glyph(glyph)
            .map_err(|error| format!("it cannot be rebuilt: {error}"))?;
    }
    let (glyf, loca, format) = outlines.build();
    out.add_table(&glyf).map_err(write)?;
    out.add_table(&loca).map_err(write)?;
    head.index_to_loc_format = i16::from(format == LocaFormat::Long);
    head.mac_style = MacStyle::empty();
    head.magic_number = Head::default().magic_number;
    out.add_table(&head).map_err(write)?;
    out.add_table(&most.table(count)).map_err(write)?;

    let mut os2: Os2 = font
        .os2()
        .map_err(|error| format!("its OS/2 table is missing or damaged: {error}"))?
        .to_owned_table();
    os2.us_weight_class = 400;
    os2.us_width_class = 5;
    os2.fs_selection =
        SelectionFlags::REGULAR | (os2.fs_selection & SelectionFlags::USE_TYPO_METRICS);
    out.add_table(&os2).map_err(write)?;
    let post = font.post().map_err(damaged("post"))?;
    out.add_table(&Post {
        version: Version16Dot16::VERSION_3_0,
        underline_position: post.underline_position(),
        underline_thickness: post.underline_thickness(),
        is_fixed_pitch: post.is_fixed_pitch(),
        ..Default::default()
    })
    .map_err(write)?;
    let names = NAMES.map(|(id, text)| NameRecord::new(3, 1, 0x409, id, text.to_owned().into()));
    out.add_table(&Name::new(names.into())).map_err(write)?;
    let cmap = characters::table(&font, count, mapped)?;
    out.add_table(&cmap).map_err(write)?;
    out.add_raw(Tag::new(b"gasp"), SMOOTH);
    layout::rebuild(&font, count, &mut out)?;

    let dropped = DROPPED
        .iter()
        .filter(|(_, tags)| tags.iter().any(|tag| has(tag)));
    Ok((dropped.map(|(what, _)| *what).collect(), out.build()))
}

fn coloured_only() -> String {
    "its letters exist only in colour; use a font with plain outlines, or an image or SVG".into()
}

impl outline::Most {
    fn table(&self, count: u16) -> Maxp {
        Maxp {
            num_glyphs: count,
            max_points: Some(self.points),
            max_contours: Some(self.contours),
            max_composite_points: Some(self.composite_points),
            max_composite_contours: Some(self.composite_contours),
            max_zones: Some(1),
            max_twilight_points: Some(0),
            max_storage: Some(0),
            max_function_defs: Some(0),
            max_instruction_defs: Some(0),
            max_stack_elements: Some(0),
            max_size_of_instructions: Some(0),
            max_component_elements: Some(self.components),
            max_component_depth: Some(self.depth),
        }
    }
}
