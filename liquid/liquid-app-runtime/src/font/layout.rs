use super::{Outcome, damaged};
use read_fonts::{FontRef, TableProvider, tables::kern::SubtableKind, types::Tag};
use std::collections::BTreeMap;
use write_fonts::{
    FontBuilder,
    from_obj::ToOwnedTable,
    tables::{gdef::Gdef, gpos::Gpos, gsub::Gsub, layout::FeatureList},
};

const PAIRS: usize = 10_000;

pub fn rebuild(font: &FontRef, count: u16, out: &mut FontBuilder) -> Outcome<()> {
    let write = |error| format!("its layout rules cannot be rebuilt: {error}");
    let has = |tag: &[u8; 4]| font.table_data(Tag::new(tag)).is_some();
    if has(b"GDEF") {
        let gdef: Gdef = font.gdef().map_err(damaged("GDEF"))?.to_owned_table();
        out.add_table(&gdef).map_err(write)?;
    }
    if has(b"GSUB") {
        let mut gsub: Gsub = font.gsub().map_err(damaged("GSUB"))?.to_owned_table();
        unnamed(gsub.feature_list.as_mut());
        unnamed(gsub.feature_list2.as_mut());
        out.add_table(&gsub).map_err(write)?;
    }
    if has(b"GPOS") {
        let mut gpos: Gpos = font.gpos().map_err(damaged("GPOS"))?.to_owned_table();
        unnamed(gpos.feature_list.as_mut());
        unnamed(gpos.feature_list2.as_mut());
        out.add_table(&gpos).map_err(write)?;
    }
    if let Some(kern) = kerning(font, count) {
        out.add_raw(Tag::new(b"kern"), kern);
    }
    Ok(())
}

fn unnamed(features: Option<&mut FeatureList>) {
    for record in features
        .into_iter()
        .flat_map(|list| &mut list.feature_records)
    {
        record.feature.feature_params = None.into();
    }
}

fn kerning(font: &FontRef, count: u16) -> Option<Vec<u8>> {
    let mut pairs = BTreeMap::new();
    let tables = font.kern().ok()?;
    let plain = tables
        .subtables()
        .flatten()
        .filter(|table| table.is_horizontal() && !table.is_cross_stream() && !table.is_variable());
    for table in plain {
        let Ok(SubtableKind::Format0(table)) = table.kind() else {
            continue;
        };
        for pair in table.pairs() {
            let key = (pair.left().to_u16(), pair.right().to_u16());
            if key.0 < count && key.1 < count {
                let held = pairs.entry(key).or_insert(0_i16);
                *held = held.saturating_add(pair.value());
            }
        }
    }
    let pairs: Vec<_> = pairs.into_iter().collect();
    if pairs.is_empty() {
        return None;
    }
    let tables = pairs.chunks(PAIRS);
    let mut out = [0, tables.len() as u16].map(u16::to_be_bytes).concat();
    for table in tables {
        let count = table.len() as u16;
        let power = count.ilog2() as u16;
        let search = 6 << power;
        let head = [
            0,
            14 + 6 * count,
            1,
            count,
            search,
            power,
            6 * count - search,
        ];
        out.extend(head.map(u16::to_be_bytes).concat());
        for ((left, right), value) in table {
            out.extend(
                [*left, *right, *value as u16]
                    .map(u16::to_be_bytes)
                    .concat(),
            );
        }
    }
    Some(out)
}
