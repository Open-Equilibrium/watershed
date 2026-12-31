mod cff;
mod characters;
mod layout;
pub mod measure;
mod outline;
mod rebuild;
pub mod unpack;
mod variation;

use crate::{
    FONT_MEMORY_LIMIT_BYTES, MAX_FONT_BYTES, MAX_FONT_REBUILT_BYTES,
    font_check::Verdict,
    memory,
    protocol::{frame, frame_bytes, read_frame},
};
use std::io::{Read, Write};

type Outcome<T> = Result<T, String>;

fn damaged<E: std::fmt::Display>(table: &str) -> impl Fn(E) -> String + '_ {
    move |error| format!("its {table} table is damaged: {error}")
}

fn rebuilt(bytes: &[u8]) -> Outcome<(Verdict, Vec<u8>)> {
    let unpacked = unpack::sfnt(bytes)?;
    let (dropped, font) = rebuild::rebuild(&unpacked)?;
    if font.len() > MAX_FONT_REBUILT_BYTES {
        return Err(format!(
            "it takes over {MAX_FONT_REBUILT_BYTES} bytes once rebuilt; use a font with fewer characters"
        ));
    }
    let measures = measure::measured(&font);
    Ok((Verdict::Rebuilt { dropped, measures }, font))
}

pub(crate) fn answer(verdict: &Verdict, font: &[u8]) -> Result<Vec<u8>, crate::AppError> {
    let mut answer = frame(verdict, crate::MAX_FONT_VERDICT_BYTES)?;
    answer.extend(frame_bytes(font));
    Ok(answer)
}

pub(crate) fn serve(input: &mut impl Read, output: &mut impl Write) -> Result<(), crate::AppError> {
    memory::cap(FONT_MEMORY_LIMIT_BYTES, None);
    let bytes = read_frame(input, MAX_FONT_BYTES)?.unwrap_or_default();
    let refused = |reason| (Verdict::Refused { reason }, Vec::new());
    let (verdict, font) = rebuilt(&bytes).unwrap_or_else(refused);
    output
        .write_all(&answer(&verdict, &font)?)
        .and_then(|()| output.flush())
        .map_err(|error| crate::error::worker(format!("the App channel failed: {error}")))
}
