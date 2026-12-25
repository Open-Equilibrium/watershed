use crate::{
    AppError, Confinement, FONT_CHECK_LIMIT_MS, MAX_FONT_BYTES, MAX_FONT_REBUILT_BYTES,
    MAX_FONT_VERDICT_BYTES,
    asset::Measures,
    error::{build, limit},
    host::start,
};
use confined_worker::{Failure, Process, frame_bytes};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub(crate) const FONT_FLAG: &str = "--font";
const STOPPED: &str = "it is damaged or too complex to check; export it again or use another font";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dropped {
    Colour,
    Vertical,
    Apple,
}

impl Dropped {
    pub fn hint(self) -> &'static str {
        match self {
            Self::Colour => {
                "its colours are not drawn, letters take the text colour; use an image or SVG where colour matters"
            }
            Self::Vertical => "it has no rules for vertical text here; text runs horizontally",
            Self::Apple => {
                "its kerning and ligatures made only for Apple's text system are not used; prefer a font with OpenType features"
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebuiltFont {
    pub bytes: Vec<u8>,
    pub measures: Option<Measures>,
    pub dropped: Vec<Dropped>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum Verdict {
    Rebuilt {
        dropped: Vec<Dropped>,
        measures: Option<Measures>,
    },
    Refused {
        reason: String,
    },
}

pub fn rebuild_font(
    program: &Path,
    confinement: Confinement,
    bytes: &[u8],
) -> Result<RebuiltFont, AppError> {
    if bytes.len() > MAX_FONT_BYTES {
        return Err(limit(format!(
            "it is over the limit of {MAX_FONT_BYTES} bytes for one font; use a font with fewer characters"
        )));
    }
    let process = start(
        program,
        confinement,
        Some(FONT_FLAG),
        MAX_FONT_REBUILT_BYTES,
    )?;
    let deadline = Instant::now() + Duration::from_millis(FONT_CHECK_LIMIT_MS);
    match answer(&process, bytes, deadline) {
        Ok((Verdict::Rebuilt { dropped, measures }, bytes)) if !bytes.is_empty() => {
            Ok(RebuiltFont {
                bytes,
                measures,
                dropped,
            })
        }
        Ok((Verdict::Refused { reason }, _)) => Err(build(reason)),
        Err(Failure::TimedOut) => Err(limit(format!(
            "its check took longer than {FONT_CHECK_LIMIT_MS} ms; use a simpler font"
        ))),
        Ok(_) | Err(_) => Err(build(STOPPED)),
    }
}

fn answer(
    process: &Process,
    bytes: &[u8],
    deadline: Instant,
) -> Result<(Verdict, Vec<u8>), Failure> {
    let verdict = process.exchange(frame_bytes(bytes), deadline)?;
    if verdict.len() > MAX_FONT_VERDICT_BYTES {
        return Err(Failure::TooBig(MAX_FONT_VERDICT_BYTES));
    }
    let verdict = serde_json::from_slice(&verdict).map_err(|_| Failure::Stopped)?;
    Ok((verdict, process.receive(deadline)?))
}
