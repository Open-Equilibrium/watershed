use super::{Outcome, damaged};
use read_fonts::{
    FontRef, TableProvider,
    tables::cmap::{CmapIterLimits, CmapSubtable, MapVariant, PlatformId},
    types::{GlyphId, Uint24},
};
use std::collections::BTreeMap;
use write_fonts::tables::cmap::{
    Cmap, CmapSubtable as NewSubtable, EncodingRecord, NonDefaultUvs, UvsMapping, VariationSelector,
};

const SYMBOLS: u32 = 0xf000;
const VARIANTS: u16 = 5;

pub fn mapped(font: &FontRef, count: u16) -> Outcome<Vec<(char, GlyphId)>> {
    let cmap = font.cmap().map_err(damaged("cmap"))?;
    let (_, record, table) = cmap
        .best_subtable()
        .filter(|(_, _, table)| !matches!(table, CmapSubtable::Format0(_)))
        .ok_or("it maps no Unicode characters")?;
    let limits = limits(count);
    let real = |gid: GlyphId| (1..u32::from(count)).contains(&gid.to_u32());
    let mut found: BTreeMap<char, GlyphId> = table
        .iter_with_limits(limits)
        .filter(|(_, gid)| real(*gid))
        .filter_map(|(code, gid)| Some((char::from_u32(code)?, gid)))
        .collect();
    if record.platform_id() == PlatformId::Windows && record.encoding_id() == 0 {
        for code in 0x20..=0xff {
            let symbol = char::from_u32(SYMBOLS + code).and_then(|symbol| found.get(&symbol));
            if let (Some(&gid), Some(plain)) = (symbol, char::from_u32(code)) {
                found.entry(plain).or_insert(gid);
            }
        }
    }
    if found.is_empty() {
        return Err("it maps no Unicode characters".into());
    }
    Ok(found.into_iter().collect())
}

fn limits(count: u16) -> CmapIterLimits {
    CmapIterLimits {
        max_char: u32::from(char::MAX),
        glyph_count: u32::from(count),
    }
}

pub fn table(font: &FontRef, count: u16, mapped: Vec<(char, GlyphId)>) -> Outcome<Cmap> {
    let mut cmap = Cmap::from_mappings(mapped).map_err(damaged("cmap"))?;
    let variants = variants(font, count)?;
    if !variants.is_empty() {
        let variants = NewSubtable::format_14(variants);
        let record = EncodingRecord::new(PlatformId::Unicode, VARIANTS, variants);
        cmap.encoding_records.push(record);
        cmap.encoding_records
            .sort_by_key(|record| (record.platform_id, record.encoding_id));
    }
    Ok(cmap)
}

fn variants(font: &FontRef, count: u16) -> Outcome<Vec<VariationSelector>> {
    let cmap = font.cmap().map_err(damaged("cmap"))?;
    let table = cmap.encoding_records().iter().find_map(|record| {
        match record.subtable(cmap.offset_data()) {
            Ok(CmapSubtable::Format14(table)) => Some(table),
            _ => None,
        }
    });
    let mut found: BTreeMap<u32, BTreeMap<u32, u16>> = BTreeMap::new();
    let all = table
        .iter()
        .flat_map(|table| table.iter_with_limits(limits(count)));
    for (character, selector, variant) in all {
        let MapVariant::Variant(gid) = variant else {
            continue;
        };
        let gid = u16::try_from(gid.to_u32()).ok().filter(|gid| *gid < count);
        if let Some(gid) = gid {
            found.entry(selector).or_default().insert(character, gid);
        }
    }
    let selectors = found.into_iter().map(|(selector, glyphs)| {
        let glyphs = glyphs.into_iter();
        let glyphs: Vec<_> = glyphs
            .map(|(character, gid)| UvsMapping::new(Uint24::new(character), gid))
            .collect();
        let glyphs = NonDefaultUvs::new(glyphs.len() as u32, glyphs);
        VariationSelector::new(Uint24::new(selector), None, Some(glyphs))
    });
    Ok(selectors.collect())
}
