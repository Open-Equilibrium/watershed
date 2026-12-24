#![allow(clippy::unwrap_used)]

mod sfnt;

use liquid_app_runtime::{
    AppError, AppErrorKind, Confinement, Dropped, FONT_CHECK_LIMIT_MS, MAX_FONT_BYTES, RebuiltFont,
    rebuild_font,
};
use read_fonts::{
    FontRef, TableProvider,
    tables::cmap::{CmapSubtable, MapVariant},
    types::GlyphId,
    types::Tag,
};
use sfnt::{Tables, cff, long, records, short, shorts, tables, woff, woff2};
use std::{path::Path, thread, time::Instant};

const WORKER: &str = env!("CARGO_BIN_EXE_liquid-app-worker");
const AHEM: &[u8] = include_bytes!("../../../app/test/css_conformance/Ahem.ttf");
const EXCALIFONT: &[u8] = include_bytes!("../../../app/assets/fonts/excalifont.ttf");

fn confinement() -> Confinement {
    if cfg!(target_os = "macos") {
        Confinement::Seatbelt
    } else {
        Confinement::UnconfinedForTests
    }
}

fn check(font: &[u8]) -> Result<RebuiltFont, AppError> {
    rebuild_font(Path::new(WORKER), confinement(), font)
}

fn changed(tag: &[u8; 4], table: Vec<u8>) -> Vec<u8> {
    sfnt::sfnt(&with(tag, table))
}

fn with(tag: &[u8; 4], table: Vec<u8>) -> Tables {
    let mut tables = tables(AHEM);
    tables.insert(*tag, table);
    tables
}

#[track_caller]
fn refused(font: &[u8], reason: &str) {
    let error = check(font).expect_err("the font is refused");
    assert!(error.message().contains(reason), "{error}");
}

fn advance(font: &FontRef, character: char) -> u16 {
    let gid = font.cmap().unwrap().map_codepoint(character).unwrap();
    font.hmtx().unwrap().advance(gid).unwrap()
}

#[test]
fn a_font_comes_back_with_its_letters_and_rules_and_without_its_programs() {
    let kept = check(EXCALIFONT).unwrap();
    assert_eq!(kept.dropped, []);
    let (old, new) = (
        FontRef::new(EXCALIFONT).unwrap(),
        FontRef::new(&kept.bytes).unwrap(),
    );
    for character in ['A', 'ß', 'é', '7'] {
        assert_eq!(advance(&old, character), advance(&new, character));
    }
    let lookups = |font: &FontRef| font.gpos().unwrap().lookup_list().unwrap().lookup_count();
    assert_eq!(lookups(&old), lookups(&new));
    let tags: Vec<_> = records(&kept.bytes).iter().map(|(tag, ..)| *tag).collect();
    let expected = [
        b"GDEF", b"GPOS", b"GSUB", b"OS/2", b"cmap", b"gasp", b"glyf", b"head", b"hhea", b"hmtx",
        b"loca", b"maxp", b"name", b"post",
    ];
    assert_eq!(tags, expected.map(|tag| *tag));
    assert!(check(&kept.bytes).is_ok());
}

#[test]
fn woff_and_woff2_unpack_to_the_same_font() {
    let plain = check(AHEM).unwrap();
    let tables = tables(AHEM);
    assert_eq!(check(&woff(&tables)).unwrap(), plain);
    assert_eq!(check(&woff2(&tables, |_, size| size)).unwrap(), plain);
}

#[test]
fn a_font_that_unpacks_to_too_much_is_refused_before_it_is_unpacked() {
    let tables = with(b"junk", vec![7; 400_000]);
    let started = Instant::now();
    refused(&woff2(&tables, |_, _| 3 << 20), "unpacks to more than");
    assert!(check(&woff2(&tables, |_, _| 200 << 20)).is_err());
    let mut packed = woff(&tables);
    packed[44 + 12..44 + 16].copy_from_slice(&[0xff; 4]);
    refused(&packed, "unpacks to more than");
    assert!(started.elapsed().as_millis() < FONT_CHECK_LIMIT_MS.into());
}

const CURVES: &[u8] = &[239, 239, 21, 239, 139, 139, 239, 139, 239, 8, 39, 6, 14];

fn postscript() -> Tables {
    let mut tables = tables(AHEM);
    tables.remove(b"glyf");
    tables.remove(b"loca");
    let glyphs = u16::from_be_bytes([tables[b"maxp"][4], tables[b"maxp"][5]]);
    let drawn: Vec<&[u8]> = (0..glyphs).map(|_| CURVES).collect();
    tables.insert(*b"CFF ", cff(&drawn));
    tables
}

#[test]
fn postscript_outlines_become_truetype_outlines() {
    let kept = check(&sfnt::sfnt(&postscript())).unwrap();
    let font = FontRef::new(&kept.bytes).unwrap();
    let glyph = font.loca(None).unwrap();
    let glyph = glyph.get_glyf(GlyphId::new(5), &font.glyf().unwrap());
    let glyph = glyph.unwrap().unwrap();
    assert_eq!((glyph.x_min(), glyph.y_min()), (100, 100));
    assert!((200..203).contains(&glyph.x_max()) && glyph.y_max() == 300);
    assert!(font.table_data(Tag::new(b"CFF ")).is_none());

    let mut broken = postscript();
    broken.get_mut(b"CFF ").unwrap().truncate(60);
    refused(&sfnt::sfnt(&broken), "CFF");
}

#[test]
fn measures_come_from_the_rebuilt_font() {
    let measures = |tables: &Tables| check(&sfnt::sfnt(tables)).unwrap().measures.unwrap();
    assert_eq!(measures(&postscript()).ex, 0.3);
    let below = FontRef::new(AHEM).unwrap().cmap().unwrap();
    let below = below.map_codepoint('p').unwrap().to_u32() as usize;
    let mut sunken = with(b"cmap", ranges(&[[120, 120, below]]));
    sunken.get_mut(b"OS/2").unwrap()[86..88].copy_from_slice(&short(555));
    assert_eq!(measures(&sunken).ex, 0.555);
    let mut weights = variable(b"wght", 1);
    assert_eq!(measures(&weights).axes, [Some([100.0, 900.0]), None, None]);
    weights.remove(b"gvar");
    assert_eq!(measures(&weights).axes, [None; 3]);
}

#[test]
fn what_an_app_cannot_draw_is_named_or_refused() {
    let mut coloured = with(b"COLR", vec![0; 14]);
    coloured.insert(*b"vmtx", vec![0; 8]);
    coloured.insert(*b"morx", vec![0; 8]);
    let kept = check(&sfnt::sfnt(&coloured)).unwrap();
    let all = [Dropped::Colour, Dropped::Vertical, Dropped::Apple];
    assert_eq!(kept.dropped, all);

    let blank = vec![0; coloured[b"loca"].len()];
    coloured.insert(*b"loca", blank);
    refused(&sfnt::sfnt(&coloured), "only in colour");
    coloured.remove(b"glyf");
    refused(&sfnt::sfnt(&coloured), "only in colour");
    coloured.insert(*b"CFF2", vec![0; 8]);
    refused(&sfnt::sfnt(&coloured), "TrueType version");
    refused(b"ttcf\0\x01\0\0", "collection");
    refused(b"%PDF", "not a TrueType");
    refused(b"", "not a TrueType");
}

#[test]
fn tables_past_the_end_over_each_other_or_missing_never_come_through() {
    let table = |tag: &[u8; 4]| {
        12 + 16
            * records(AHEM)
                .iter()
                .position(|(name, ..)| name == tag)
                .unwrap()
    };
    for (tag, field, value) in [
        (b"glyf", 8, usize::MAX),
        (b"cmap", 8, AHEM.len()),
        (b"hmtx", 12, usize::MAX),
        (b"head", 12, 3),
        (b"maxp", 8, AHEM.len() - 1),
    ] {
        let mut font = AHEM.to_vec();
        let at = table(tag) + field;
        font[at..at + 4].copy_from_slice(&long(value));
        assert!(check(&font).is_err(), "{}", String::from_utf8_lossy(tag));
    }
    for length in [0, 3, 11, 12, 100, AHEM.len() / 2] {
        assert!(check(&AHEM[..length]).is_err(), "{length}");
    }
    let mut overlapping = AHEM.to_vec();
    let head = records(AHEM)
        .iter()
        .find(|(tag, ..)| tag == b"head")
        .unwrap()
        .1;
    for tag in [b"glyf", b"OS/2"] {
        let at = table(tag) + 8;
        overlapping[at..at + 4].copy_from_slice(&long(head));
    }
    assert!(check(&overlapping).is_err());
    let mut bare = tables(AHEM);
    bare.remove(b"OS/2");
    refused(&sfnt::sfnt(&bare), "OS/2");
}

fn composite(parts: &[usize]) -> Vec<u8> {
    let mut glyph = shorts(&[-1, 0, 0, 0, 0]);
    for (index, part) in parts.iter().enumerate() {
        let more = if index + 1 < parts.len() { 0x20 } else { 0 };
        glyph.extend(shorts(&[2 | more, *part as i32, 0]));
    }
    glyph
}

fn drawn(glyphs: &[Vec<u8>]) -> Vec<u8> {
    let mut tables = tables(AHEM);
    let count = tables[b"loca"].len() / 2 - 1;
    let (mut glyf, mut loca) = (Vec::new(), vec![0; 4]);
    for glyph in 0..count {
        glyf.extend(glyphs.get(glyph).into_iter().flatten());
        glyf.resize(glyf.len().next_multiple_of(4), 0);
        loca.extend(long(glyf.len()));
    }
    tables.insert(*b"glyf", glyf);
    tables.insert(*b"loca", loca);
    tables.get_mut(b"head").unwrap()[50..52].copy_from_slice(&[0, 1]);
    sfnt::sfnt(&tables)
}

#[test]
fn letters_built_from_themselves_or_from_too_many_parts_are_refused() {
    let point = [shorts(&[1, 0, 0, 0, 0, 0, 0]), vec![1, 0, 0, 0, 0]].concat();
    assert!(check(&drawn(&[point.clone(), composite(&[0, 0])])).is_ok());
    refused(&drawn(&[composite(&[0])]), "nested too deeply");
    refused(
        &drawn(&[composite(&[1]), composite(&[0])]),
        "nested too deeply",
    );
    refused(&drawn(&[point.clone(), composite(&[0; 33_000])]), "parts");
    refused(&drawn(&[composite(&[60_000])]), "does not exist");
    let doubled: Vec<_> = std::iter::once(point.clone())
        .chain((0..3).map(|level| composite(&[level; 200])))
        .collect();
    refused(&drawn(&doubled), "points");
    let chain = std::iter::once(point.clone()).chain((0..12).map(|level| composite(&[level])));
    refused(&drawn(&chain.collect::<Vec<_>>()), "nested too deeply");
    let empty = std::iter::once(Vec::new()).chain((0..4).map(|level| composite(&[level; 200])));
    refused(&drawn(&empty.collect::<Vec<_>>()), "parts");
}

#[test]
fn a_wrong_maxp_is_replaced_by_the_true_sizes_or_refused() {
    let mut maxp = tables(AHEM)[b"maxp"].clone();
    maxp[6..].fill(0);
    let kept = check(&changed(b"maxp", maxp.clone())).unwrap();
    assert_eq!(kept, check(AHEM).unwrap());
    let font = FontRef::new(&kept.bytes).unwrap();
    assert!(font.maxp().unwrap().max_points().unwrap() > 0);
    maxp[4..6].copy_from_slice(&[0, 0]);
    refused(&changed(b"maxp", maxp.clone()), "no glyphs");
    maxp[4..6].copy_from_slice(&[0xff, 0xff]);
    assert!(check(&changed(b"maxp", maxp)).is_err());
}

fn ranges(groups: &[[usize; 3]]) -> Vec<u8> {
    let mut table = [&shorts(&[0, 1, 3, 10])[..], &long(12), &shorts(&[12, 0])].concat();
    table.extend([long(16 + 12 * groups.len()), long(0), long(groups.len())].concat());
    table.extend(groups.as_flattened().iter().flat_map(|value| long(*value)));
    table
}

fn variants(glyph: usize) -> Vec<u8> {
    let letters = ranges(&[[65, 90, 5]]).split_off(12);
    let head = shorts(&[0, 2, 0, 5]);
    let head = [head, long(20 + letters.len()).to_vec(), shorts(&[3, 10])];
    let selector = [&[14][..], &long(30), &long(1), &[0, 0xfe, 0], &long(0)];
    let glyphs = [&long(21)[..], &long(1), &[0, 0, 65], &short(glyph)];
    [
        head.concat(),
        long(20).to_vec(),
        letters,
        vec![0],
        selector.concat(),
        glyphs.concat(),
    ]
    .concat()
}

#[test]
fn a_letter_keeps_the_variants_a_selector_picks() {
    let variant = |glyph: usize| {
        let kept = check(&changed(b"cmap", variants(glyph))).unwrap();
        let font = FontRef::new(&kept.bytes).unwrap();
        let cmap = font.cmap().unwrap();
        assert_eq!(cmap.map_codepoint('A'), Some(GlyphId::new(5)));
        let mut subtables = cmap.encoding_records().iter();
        subtables.find_map(|record| match record.subtable(cmap.offset_data()) {
            Ok(CmapSubtable::Format14(table)) => table.map_variant('A', '\u{fe00}'),
            _ => None,
        })
    };
    assert_eq!(variant(9), Some(MapVariant::Variant(GlyphId::new(9))));
    assert_eq!(variant(60_000), None);
}

#[test]
fn character_ranges_of_billions_end_quickly() {
    let started = Instant::now();
    let all = ranges(&[[0, u32::MAX as usize, 1]]);
    let kept = check(&changed(b"cmap", all));
    assert!(kept.is_ok_and(|font| font.bytes.len() < 100_000));
    let repeated = ranges(&vec![[0, u32::MAX as usize, 1]; 300_000]);
    assert!(check(&changed(b"cmap", repeated)).is_ok_and(|font| font.bytes.len() < 100_000));
    refused(&changed(b"cmap", ranges(&[])), "no Unicode characters");
    assert!(started.elapsed().as_millis() < FONT_CHECK_LIMIT_MS.into());
}

const SQUARE: GlyphId = GlyphId::new(5);

fn variable(axis: &[u8; 4], axes: usize) -> Tables {
    let mut fvar = [&shorts(&[1, 0, 16, 2, axes as i32, 20, 0, 4 + 4 * axes as i32])[..]].concat();
    for _ in 0..axes {
        fvar.extend(
            [
                &axis[..],
                &long(100 << 16),
                &long(400 << 16),
                &long(900 << 16),
            ]
            .concat(),
        );
        fvar.extend(shorts(&[0, 999]));
    }
    let glyphs = tables(AHEM)[b"loca"].len() / 2 - 1;
    let mut gvar = [
        &shorts(&[1, 0, 1, 0])[..],
        &long(0),
        &shorts(&[glyphs as i32, 1]),
    ]
    .concat();
    gvar.extend(long(20 + 4 * (glyphs + 1)));
    let moved = SQUARE.to_u32() as usize;
    let tuple = shorts(&[1, 10, 11, 0xa000, 0x4000]);
    let wider = [&[0, 7][..], &[10; 8], &[0x87]].concat();
    let data = [&tuple[..], &wider, &[0; 1]].concat();
    gvar.extend((0..=glyphs).flat_map(|glyph| long(if glyph > moved { data.len() } else { 0 })));
    gvar.extend(data);
    let mut tables = tables(AHEM);
    tables.insert(*b"fvar", fvar);
    tables.insert(*b"gvar", gvar);
    tables
}

#[test]
fn variable_weights_stay_and_wrong_axes_are_refused() {
    let kept = check(&sfnt::sfnt(&variable(b"wght", 1))).unwrap();
    let font = FontRef::new(&kept.bytes).unwrap();
    let axis = font.fvar().unwrap().axes().unwrap()[0];
    assert_eq!(axis.axis_tag(), Tag::new(b"wght"));
    assert_eq!(axis.max_value().to_f64(), 900.0);
    let gvar = font.gvar().unwrap();
    let moved = gvar.glyph_variation_data(SQUARE).unwrap().unwrap();
    let moved: Vec<_> = moved.tuples().next().unwrap().deltas().collect();
    assert_eq!(moved.len(), 8);
    assert!(
        moved
            .iter()
            .all(|delta| (delta.x_delta, delta.y_delta) == (10, 0))
    );
    let names = font.name().unwrap();
    let named =
        |record: &read_fonts::tables::name::NameRecord| record.name_id() == axis.axis_name_id();
    assert!(names.name_record().iter().any(named));
    refused(&sfnt::sfnt(&variable(b"\0\xff\0\0", 1)), "wrong axes");
    refused(&sfnt::sfnt(&variable(b"wght", 2)), "wrong axes");
}

fn overlapping_scripts() -> Vec<u8> {
    let (scripts, languages) = (9_000, 9_000);
    let mut gsub = shorts(&[1, 0, 10, 0, 0]);
    let list = 2 + 6 * scripts;
    gsub.extend(short(scripts));
    for _ in 0..scripts {
        gsub.extend([&b"latn"[..], &short(list)].concat());
    }
    gsub.extend([short(0), short(languages)].concat());
    for _ in 0..languages {
        gsub.extend([&b"DEU "[..], &short(4 + 6 * languages)].concat());
    }
    gsub.extend(shorts(&[0, 0xffff, 0]));
    gsub
}

#[test]
fn a_font_that_needs_too_much_memory_ends_its_own_process() {
    let started = Instant::now();
    refused(&changed(b"GSUB", overlapping_scripts()), "too complex");
    assert!(started.elapsed().as_millis() < FONT_CHECK_LIMIT_MS.into());
}

#[test]
fn a_font_over_the_size_limit_never_starts_a_check() {
    let error = rebuild_font(
        Path::new("/nowhere"),
        confinement(),
        &vec![0; MAX_FONT_BYTES + 1],
    );
    assert_eq!(error.unwrap_err().kind(), AppErrorKind::Limit);
}

#[cfg(unix)]
mod hostile_worker {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn answers(name: &str, script: &str) -> Result<RebuiltFont, AppError> {
        let folder = std::env::temp_dir();
        let path = folder.join(format!("liquid-font-{name}-{}", std::process::id()));
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let outcome = rebuild_font(&path, Confinement::UnconfinedForTests, AHEM);
        std::fs::remove_file(&path).unwrap();
        outcome
    }

    #[test]
    fn a_check_that_never_ends_is_stopped() {
        let started = Instant::now();
        let error = answers("sleeps", "exec /bin/sleep 60").unwrap_err();
        assert_eq!(error.kind(), AppErrorKind::Limit);
        let took = started.elapsed().as_millis() as u64;
        assert!((FONT_CHECK_LIMIT_MS..FONT_CHECK_LIMIT_MS * 3).contains(&took));
    }

    #[test]
    fn a_dead_silent_or_lying_check_gives_no_font() {
        for (name, script) in [
            ("dies", "exit 1"),
            ("silent", "/bin/cat >/dev/null"),
            ("huge", "printf '\\377\\377\\377\\377'"),
            ("text", "printf '\\0\\0\\0\\2{}'"),
            (
                "empty",
                "printf '\\0\\0\\0\\041{\"status\":\"rebuilt\",\"dropped\":[]}\\0\\0\\0\\0'",
            ),
        ] {
            assert!(answers(name, script).is_err(), "{name}");
        }
    }

    #[test]
    fn a_check_without_confinement_or_worker_gives_no_font() {
        assert!(rebuild_font(Path::new("/nowhere"), confinement(), AHEM).is_err());
        let bare = std::process::Command::new(WORKER).arg("--font").output();
        assert_eq!(bare.unwrap().status.code(), Some(2));
    }
}

struct Damage(u64);

impl Damage {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }

    fn copy(&mut self, font: &[u8]) -> Vec<u8> {
        let tables = match font {
            [b'w', b'O', b'F', ..] => vec![(*b"wOFF", 0, font.len())],
            _ => records(font),
        };
        let (_, offset, length) = tables[self.next(tables.len())];
        let mut copy = font.to_vec();
        match self.next(8) {
            0 => copy.truncate(self.next(font.len())),
            1 => copy[self.next(12 + 16 * tables.len())] = self.next(256) as u8,
            kind => {
                let reach = if kind < 5 { length.min(200) } else { length };
                for _ in 0..=self.next(8) {
                    let at = (offset + self.next(reach)).min(font.len() - 2);
                    let value = [0, 1, 0x7fff, 0x8000, 0xffff, self.next(65_536)][self.next(6)];
                    copy[at..at + 2].copy_from_slice(&short(value));
                }
            }
        }
        copy
    }
}

#[test]
fn damaged_copies_of_a_font_are_refused_or_come_back_readable() {
    let runs: u64 = std::env::var("FONT_DAMAGE_RUNS").map_or(400, |runs| runs.parse().unwrap());
    let font = std::env::var("FONT_DAMAGE_FILE").map(|path| std::fs::read(path).unwrap());
    let packed = woff2(&tables(EXCALIFONT), |_, size| size);
    let fonts = match &font {
        Ok(font) => [&font[..]; 2],
        Err(_) => [EXCALIFONT, &packed],
    };
    let counted = thread::scope(|scope| {
        let part = |part: u64| {
            scope.spawn(move || {
                let mut counts = [0_u64; 3];
                for run in (part..runs).step_by(4) {
                    let font = fonts[run as usize / 4 % 2];
                    let copy = Damage((run + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15)).copy(font);
                    counts[match rebuild_font(
                        Path::new(WORKER),
                        Confinement::UnconfinedForTests,
                        &copy,
                    ) {
                        Ok(kept) => {
                            let again = rebuild_font(
                                Path::new(WORKER),
                                Confinement::UnconfinedForTests,
                                &kept.bytes,
                            );
                            assert!(again.is_ok(), "run {run}: {again:?}");
                            0
                        }
                        Err(error) if error.message().contains("too complex") => 2,
                        Err(error) => {
                            assert_ne!(error.kind(), AppErrorKind::Limit, "run {run}: {error}");
                            1
                        }
                    }] += 1;
                }
                counts
            })
        };
        let parts: Vec<_> = (0..4).map(part).collect();
        let parts = parts.into_iter().map(|part| part.join().unwrap());
        parts
            .reduce(|a, b| [0, 1, 2].map(|kind| a[kind] + b[kind]))
            .unwrap()
    });
    let [accepted, refused, stopped] = counted;
    println!("{runs} damaged copies: {accepted} rebuilt, {refused} refused, {stopped} stopped");
    assert!(accepted > 0 && refused > 0);
}
