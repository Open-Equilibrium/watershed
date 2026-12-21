mod cff;
mod characters;
mod layout;
mod memory;
mod outline;
mod rebuild;
pub mod unpack;
mod variation;

use crate::{
    FONT_MEMORY_LIMIT_BYTES, MAX_FONT_BYTES, MAX_FONT_REBUILT_BYTES,
    font_check::{Dropped, Verdict},
    protocol::{frame, frame_bytes, read_frame},
};
use std::io::{Read, Write};

pub use memory::CappedAllocator;

type Outcome<T> = Result<T, String>;

fn damaged<E: std::fmt::Display>(table: &str) -> impl Fn(E) -> String + '_ {
    move |error| format!("its {table} table is damaged: {error}")
}

fn rebuilt(bytes: &[u8]) -> Outcome<(Vec<Dropped>, Vec<u8>)> {
    let unpacked = unpack::sfnt(bytes)?;
    let (dropped, font) = rebuild::rebuild(&unpacked)?;
    if font.len() > MAX_FONT_REBUILT_BYTES {
        return Err(format!(
            "it takes over {MAX_FONT_REBUILT_BYTES} bytes once rebuilt; use a font with fewer characters"
        ));
    }
    Ok((dropped, font))
}

pub(crate) fn serve(input: &mut impl Read, output: &mut impl Write) -> Result<(), crate::AppError> {
    memory::cap(FONT_MEMORY_LIMIT_BYTES);
    let bytes = read_frame(input, MAX_FONT_BYTES)?.unwrap_or_default();
    let (verdict, font) = match rebuilt(&bytes) {
        Ok((dropped, font)) => (Verdict::Rebuilt { dropped }, font),
        Err(reason) => (Verdict::Refused { reason }, Vec::new()),
    };
    let mut answer = frame(&verdict, crate::MAX_FONT_VERDICT_BYTES)?;
    answer.extend(frame_bytes(&font));
    output
        .write_all(&answer)
        .and_then(|()| output.flush())
        .map_err(|error| crate::error::worker(format!("the App channel failed: {error}")))
}
