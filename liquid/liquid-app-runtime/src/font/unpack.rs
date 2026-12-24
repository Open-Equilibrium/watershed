use super::Outcome;
use crate::MAX_FONT_UNPACKED_BYTES;
use flate2::{Decompress, FlushDecompress};
use std::borrow::Cow;

const WOFF_HEADER: usize = 44;
const WOFF_RECORD: usize = 20;

pub fn sfnt(bytes: &[u8]) -> Outcome<Cow<'_, [u8]>> {
    match bytes.get(..4) {
        Some(b"\0\x01\0\0" | b"OTTO" | b"true") => Ok(Cow::Borrowed(bytes)),
        Some(b"wOF2") => woff2(bytes).map(Cow::Owned),
        Some(b"wOFF") => woff(bytes).map(Cow::Owned),
        Some(b"ttcf") => {
            Err("it is a collection of several fonts; save the one you need as its own file".into())
        }
        _ => Err("it is not a TrueType, OpenType, WOFF or WOFF2 font".into()),
    }
}

fn number(bytes: &[u8], at: usize) -> Outcome<usize> {
    let four = bytes.get(at..at + 4).and_then(|four| four.try_into().ok());
    let four = four.ok_or("it ends early")?;
    Ok(u32::from_be_bytes(four) as usize)
}

fn fits(size: usize) -> Outcome<()> {
    match size <= MAX_FONT_UNPACKED_BYTES {
        true => Ok(()),
        false => Err(format!(
            "it unpacks to more than {MAX_FONT_UNPACKED_BYTES} bytes; use a font with fewer characters"
        )),
    }
}

fn damaged(error: wuff::WuffErr) -> String {
    format!("its compressed data is damaged: {error:?}")
}

fn woff2(bytes: &[u8]) -> Outcome<Vec<u8>> {
    if bytes.get(4..8) == Some(b"ttcf") {
        return sfnt(b"ttcf").map(Cow::into_owned);
    }
    fits(number(bytes, 16)?)?;
    let mut packed = 0;
    let _ = wuff::decompress_woff2_with_custom_brotli(bytes, &mut |_, size| {
        packed = size;
        Err("only the size is wanted".into())
    });
    fits(packed)?;
    wuff::decompress_woff2(bytes).map_err(damaged)
}

fn woff(bytes: &[u8]) -> Outcome<Vec<u8>> {
    let tables = number(bytes, 12)? >> 16;
    let sizes = (0..tables).map(|table| number(bytes, WOFF_HEADER + WOFF_RECORD * table + 12));
    fits(sizes.sum::<Outcome<usize>>()?)?;
    wuff::decompress_woff1_with_custom_z(bytes, &mut |packed, size| {
        let mut table = Vec::with_capacity(size);
        Decompress::new(true).decompress_vec(packed, &mut table, FlushDecompress::Finish)?;
        Ok(table)
    })
    .map_err(damaged)
}
