use std::{collections::BTreeSet, thread};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use liquid_app_runtime::{
    AppError, AppErrorKind, MAX_APP_FONT_BYTES, MAX_APP_FONTS, RebuiltFont, rebuild_font,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::app::{AppBlock, AppRuntime};

const MAX_FONT_CHECKS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppFontFamily {
    pub key: String,
    pub fonts: Vec<Vec<u8>>,
}

impl AppRuntime {
    pub fn font_family(
        &self,
        app: &AppBlock,
        files: &[String],
        held: &[String],
    ) -> Result<AppFontFamily, AppError> {
        if files.len() > MAX_APP_FONTS {
            return Err(too_many());
        }
        let mut seen = BTreeSet::new();
        let texts: Vec<&String> = files
            .iter()
            .filter(|name| seen.insert(*name))
            .filter_map(|name| app.files.get(name))
            .collect();
        let mut hasher = Sha256::new();
        for text in &texts {
            hasher.update(Sha256::digest(text.as_bytes()));
        }
        let key: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let mut fonts = Vec::new();
        let mut size = Size::default();
        if !held.contains(&key) {
            for text in texts {
                match self.font(text) {
                    Ok(font) => {
                        size.add(font.bytes.len())?;
                        fonts.push(font.bytes);
                    }
                    Err(error) if error.kind() == AppErrorKind::Build => {}
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(AppFontFamily { key, fonts })
    }

    fn font(&self, text: &str) -> Result<RebuiltFont, AppError> {
        let text: String = text.split_ascii_whitespace().collect();
        let bytes = STANDARD
            .decode(text)
            .map_err(|_| AppError::new(AppErrorKind::Build, "a font is stored as base64 text"))?;
        rebuild_font(&self.program, self.confinement, &bytes)
    }

    pub(crate) fn font_report(&self, app: &AppBlock, faces: &Value) -> FontReport {
        let mut report = FontReport::default();
        let faces = faces.as_array().into_iter().flatten();
        if faces.clone().count() > MAX_APP_FONTS {
            report.errors.push(too_many().message().to_owned());
            return report;
        }
        let mut seen = BTreeSet::new();
        let faces: Vec<_> = faces
            .filter_map(|face| {
                let (file, place) = (face["file"].as_str()?, face["place"].as_str()?);
                let text = app.files.get(file).filter(|_| seen.insert(file))?;
                Some((file, place, text))
            })
            .collect();
        let mut size = Size::default();
        let mut fits = Ok(());
        for side in faces.chunks(MAX_FONT_CHECKS) {
            let checked: Vec<_> = thread::scope(|scope| {
                let started = side
                    .iter()
                    .map(|(.., text)| scope.spawn(|| self.font(text)));
                let started: Vec<_> = started.collect();
                started.into_iter().map(|check| check.join()).collect()
            });
            for ((file, place, _), checked) in side.iter().zip(checked) {
                match checked {
                    Ok(Ok(font)) => {
                        fits = size.add(font.bytes.len());
                        let notes = font.dropped.iter().map(|dropped| dropped.hint());
                        let notes = notes.map(|hint| format!("{place}: {file}: {hint}"));
                        report.notes.extend(notes);
                    }
                    Ok(Err(error)) => report.errors.push(format!("{place}: {file}: {error}")),
                    Err(_) => report
                        .errors
                        .push(format!("{place}: {file}: its check failed")),
                }
            }
        }
        if let Err(error) = fits {
            report.errors.push(error.message().to_owned());
        }
        report
    }
}

#[derive(Default)]
pub(crate) struct FontReport {
    pub(crate) errors: Vec<String>,
    pub(crate) notes: Vec<String>,
}

#[derive(Default)]
struct Size(usize);

impl Size {
    fn add(&mut self, bytes: usize) -> Result<(), AppError> {
        self.0 += bytes;
        if self.0 <= MAX_APP_FONT_BYTES {
            return Ok(());
        }
        Err(AppError::new(
            AppErrorKind::Limit,
            format!(
                "the App's fonts take {} bytes, over the limit of {MAX_APP_FONT_BYTES}; use fewer fonts or fonts with fewer characters",
                self.0
            ),
        ))
    }
}

fn too_many() -> AppError {
    AppError::new(
        AppErrorKind::Limit,
        format!(
            "an App has at most {MAX_APP_FONTS} @font-face rules; use fewer weights and styles"
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::{MAX_APP_FONT_BYTES, Size};

    #[test]
    fn the_fonts_of_an_app_share_one_limit() {
        let mut size = Size::default();
        assert!(size.add(MAX_APP_FONT_BYTES).is_ok());
        let over = size.add(1).unwrap_err();
        assert!(over.message().contains("use fewer fonts"), "{over}");
        assert!(size.add(0).is_err());
    }
}
