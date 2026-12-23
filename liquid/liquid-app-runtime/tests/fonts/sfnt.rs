use flate2::{Compression, write::ZlibEncoder};
use std::{collections::BTreeMap, io::Write};

pub type Tables = BTreeMap<[u8; 4], Vec<u8>>;

pub fn short(value: usize) -> [u8; 2] {
    (value as u16).to_be_bytes()
}

pub fn long(value: usize) -> [u8; 4] {
    (value as u32).to_be_bytes()
}

pub fn shorts(values: &[i32]) -> Vec<u8> {
    let bytes = values.iter().map(|value| (*value as u16).to_be_bytes());
    bytes.collect::<Vec<_>>().concat()
}

pub fn number(bytes: &[u8], at: usize) -> usize {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

pub fn records(font: &[u8]) -> Vec<([u8; 4], usize, usize)> {
    let count = usize::from(u16::from_be_bytes([font[4], font[5]]));
    let record = |table: usize| 12 + 16 * table;
    let read = |at: usize| {
        let tag = font[at..at + 4].try_into().unwrap();
        (tag, number(font, at + 8), number(font, at + 12))
    };
    (0..count).map(record).map(read).collect()
}

pub fn tables(font: &[u8]) -> Tables {
    let table = |(tag, at, length)| (tag, font[at..at + length].to_vec());
    records(font).into_iter().map(table).collect()
}

pub fn sfnt(tables: &Tables) -> Vec<u8> {
    let mut font = [&b"\0\x01\0\0"[..], &short(tables.len()), &[0; 6]].concat();
    let mut at = 12 + 16 * tables.len();
    for (tag, table) in tables {
        font.extend([&tag[..], &[0; 4], &long(at), &long(table.len())].concat());
        at += table.len().next_multiple_of(4);
    }
    for table in tables.values() {
        font.extend(table);
        font.resize(font.len().next_multiple_of(4), 0);
    }
    font
}

pub fn woff(tables: &Tables) -> Vec<u8> {
    let count = [short(tables.len()), short(0)].concat();
    let mut font = [&b"wOFF\0\x01\0\0"[..], &[0; 4], &count, &[0; 28]].concat();
    let mut at = 44 + 20 * tables.len();
    let mut body = Vec::new();
    for (tag, table) in tables {
        let mut packer = ZlibEncoder::new(Vec::new(), Compression::best());
        packer.write_all(table).unwrap();
        let packed = packer.finish().unwrap();
        let stored = if packed.len() < table.len() {
            &packed
        } else {
            table
        };
        let sizes = [long(at), long(stored.len()), long(table.len()), [0; 4]];
        font.extend([&tag[..], &sizes.concat()].concat());
        body.extend(stored);
        body.resize(body.len().next_multiple_of(4), 0);
        at = 44 + 20 * tables.len() + body.len();
    }
    font.extend(body);
    let length = long(font.len());
    font[8..12].copy_from_slice(&length);
    font
}

fn base128(value: usize) -> Vec<u8> {
    let digits = (0..5)
        .rev()
        .map(|digit| (value >> (7 * digit)) as u8 & 0x7f);
    let mut digits: Vec<u8> = digits.skip_while(|digit| *digit == 0).collect();
    if digits.is_empty() {
        digits.push(0);
    }
    let last = digits.len() - 1;
    digits[..last].iter_mut().for_each(|digit| *digit |= 0x80);
    digits
}

fn stored_brotli(bytes: &[u8]) -> Vec<u8> {
    let mut stream = vec![0x0c];
    for (index, chunk) in bytes.chunks(1 << 16).enumerate() {
        let header = ((chunk.len() - 1) << 3) | (1 << 19);
        if index == 0 {
            stream = (header << 1).to_le_bytes()[..3].to_vec();
        } else {
            stream.extend(&header.to_le_bytes()[..3]);
        }
        stream.extend(chunk);
    }
    stream.push(3);
    stream
}

pub fn woff2(tables: &Tables, claimed: impl Fn(&[u8; 4], usize) -> usize) -> Vec<u8> {
    let mut directory = Vec::new();
    let mut tables: Vec<_> = tables.iter().collect();
    tables.sort_by_key(|(tag, _)| if *tag == b"loca" { b"glyg" } else { *tag });
    let unpacked = tables.iter().map(|(_, table)| table.len());
    let unpacked = 12
        + unpacked
            .map(|size| 16 + size.next_multiple_of(4))
            .sum::<usize>();
    for (tag, table) in &tables {
        let untransformed = if matches!(*tag, b"glyf" | b"loca") {
            3 << 6
        } else {
            0
        };
        directory.push(untransformed | 63);
        directory.extend(*tag);
        directory.extend(base128(claimed(tag, table.len())));
    }
    let body: Vec<u8> = tables
        .iter()
        .flat_map(|(_, table)| *table)
        .copied()
        .collect();
    let stream = stored_brotli(&body);
    let length = (48 + directory.len() + stream.len()).next_multiple_of(4);
    let mut font = [
        &b"wOF2\0\x01\0\0"[..],
        &long(length),
        &short(tables.len()),
        &[0; 2],
        &long(unpacked),
        &long(stream.len()),
        &[0; 24],
        &directory,
        &stream,
    ]
    .concat();
    font.resize(length, 0);
    font
}

fn index(items: &[&[u8]]) -> Vec<u8> {
    if items.is_empty() {
        return vec![0, 0];
    }
    let mut out = [&short(items.len())[..], &[2]].concat();
    let mut at = 1;
    out.extend(short(at));
    for item in items {
        at += item.len();
        out.extend(short(at));
    }
    out.extend(items.concat());
    out
}

fn operand(value: usize) -> Vec<u8> {
    [&[29][..], &long(value)].concat()
}

pub fn cff(glyphs: &[&[u8]]) -> Vec<u8> {
    let names = [vec![1, 0, 4, 2], index(&[b"Test"])].concat();
    let strings = [index(&[]), index(&[])].concat();
    let drawn = index(glyphs);
    let top = |glyphs: usize, private: usize| {
        let entries = [
            operand(glyphs),
            vec![17],
            operand(0),
            operand(private),
            vec![18],
        ];
        index(&[&entries.concat()])
    };
    let start = names.len() + top(0, 0).len() + strings.len();
    [names, top(start, start + drawn.len()), strings, drawn].concat()
}
