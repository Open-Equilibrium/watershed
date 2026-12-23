use crate::{
    AppError, Confinement, FONT_CHECK_LIMIT_MS, MAX_FONT_BYTES, MAX_FONT_REBUILT_BYTES,
    MAX_FONT_VERDICT_BYTES,
    asset::Measures,
    error::{build, limit, worker},
    protocol::{frame_bytes, read_frame},
    sandbox,
};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Write},
    path::Path,
    process::{Child, Stdio},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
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

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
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
    let child = sandbox::command(&sandbox::worker_file(program)?, confinement)?
        .arg(FONT_FLAG)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| worker(format!("the App worker did not start: {error}")))?;
    let mut running = Running(child);
    let mut stdin = running.0.stdin.take().expect("stdin is piped");
    let mut stdout = running.0.stdout.take().expect("stdout is piped");
    let request = frame_bytes(bytes);
    let (answers, answered) = mpsc::channel();
    thread::spawn(move || {
        let _ = stdin.write_all(&request);
        drop(stdin);
        let _ = answers.send(answer(&mut stdout));
    });
    match answered.recv_timeout(Duration::from_millis(FONT_CHECK_LIMIT_MS)) {
        Ok(Some((Verdict::Rebuilt { dropped, measures }, bytes))) if !bytes.is_empty() => {
            Ok(RebuiltFont {
                bytes,
                measures,
                dropped,
            })
        }
        Ok(Some((Verdict::Refused { reason }, _))) => Err(build(reason)),
        Ok(_) | Err(RecvTimeoutError::Disconnected) => Err(build(STOPPED)),
        Err(RecvTimeoutError::Timeout) => Err(limit(format!(
            "its check took longer than {FONT_CHECK_LIMIT_MS} ms; use a simpler font"
        ))),
    }
}

fn answer(output: &mut impl io::Read) -> Option<(Verdict, Vec<u8>)> {
    let verdict = read_frame(output, MAX_FONT_VERDICT_BYTES).ok()??;
    let verdict = serde_json::from_slice(&verdict).ok()?;
    Some((verdict, read_frame(output, MAX_FONT_REBUILT_BYTES).ok()??))
}
