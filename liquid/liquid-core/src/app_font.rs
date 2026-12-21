use std::collections::BTreeSet;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use liquid_app_runtime::{
    AppError, AppErrorKind, MAX_APP_FONT_BYTES, MAX_APP_FONTS, RebuiltFont, rebuild_font,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::app::{AppBlock, AppRuntime};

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
        let texts: Vec<&String> = files
            .iter()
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
        if !held.contains(&key) {
            for text in texts {
                match self.font(text) {
                    Ok(font) => fonts.push(font.bytes),
                    Err(error) if error.kind() == AppErrorKind::Worker => return Err(error),
                    Err(_) => {}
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
        let (mut seen, mut size) = (BTreeSet::new(), 0);
        for face in faces {
            let (Some(file), Some(place)) = (face["file"].as_str(), face["place"].as_str()) else {
                continue;
            };
            let Some(text) = app.files.get(file).filter(|_| seen.insert(file)) else {
                continue;
            };
            match self.font(text) {
                Ok(font) => {
                    size += font.bytes.len();
                    let notes = font.dropped.iter().map(|dropped| dropped.hint());
                    let notes = notes.map(|hint| format!("{place}: {file}: {hint}"));
                    report.notes.extend(notes);
                }
                Err(error) => report.errors.push(format!("{place}: {file}: {error}")),
            }
        }
        if size > MAX_APP_FONT_BYTES {
            report.errors.push(format!(
                "the App's fonts take {size} bytes, over the limit of {MAX_APP_FONT_BYTES}; use fewer fonts or fonts with fewer characters"
            ));
        }
        report
    }
}

#[derive(Default)]
pub(crate) struct FontReport {
    pub(crate) errors: Vec<String>,
    pub(crate) notes: Vec<String>,
}

fn too_many() -> AppError {
    AppError::new(
        AppErrorKind::Limit,
        format!(
            "an App has at most {MAX_APP_FONTS} @font-face rules; use fewer weights and styles"
        ),
    )
}
