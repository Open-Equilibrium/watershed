use std::collections::BTreeSet;

use liquid_app_runtime::{
    AppError, AppErrorKind, Asset, MAX_APP_FONT_BYTES, MAX_APP_FONTS, rebuild_font,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::Error;
use crate::app::{AppBlock, AppRuntime, app_error};
use crate::app_files::{AppAsset, AppFiles};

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
        mut read: impl FnMut(&AppAsset) -> Result<Vec<u8>, Error>,
    ) -> Result<AppFontFamily, Error> {
        if files.len() > MAX_APP_FONTS {
            return Err(app_error(too_many()));
        }
        let mut seen = BTreeSet::new();
        let assets: Vec<&AppAsset> = files
            .iter()
            .filter(|name| seen.insert(*name))
            .filter_map(|name| app.files.assets.get(name))
            .filter(|asset| matches!(asset.facts, Asset::Font(_)))
            .collect();
        let mut hasher = Sha256::new();
        for asset in &assets {
            hasher.update(asset.attachment.as_str());
        }
        let key: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let mut fonts = Vec::new();
        let mut size = Size::default();
        if !held.contains(&key) {
            for asset in assets {
                match rebuild_font(&self.program, self.confinement, &read(asset)?) {
                    Ok(font) => {
                        size.add(font.bytes.len() as u64).map_err(app_error)?;
                        fonts.push(font.bytes);
                    }
                    Err(error) if error.kind() == AppErrorKind::Build => {}
                    Err(error) => return Err(app_error(error)),
                }
            }
        }
        Ok(AppFontFamily { key, fonts })
    }
}

#[derive(Default)]
pub(crate) struct FontReport {
    pub(crate) errors: Vec<String>,
    pub(crate) notes: Vec<String>,
}

impl FontReport {
    pub(crate) fn of(files: &AppFiles, faces: &Value) -> Self {
        let mut report = Self::default();
        let faces = faces.as_array().into_iter().flatten();
        if faces.clone().count() > MAX_APP_FONTS {
            report.errors.push(too_many().message().to_owned());
            return report;
        }
        let mut seen = BTreeSet::new();
        let mut size = Size::default();
        let mut fits = Ok(());
        for face in faces {
            let (Some(file), Some(place)) = (face["file"].as_str(), face["place"].as_str()) else {
                continue;
            };
            let asset = files.assets.get(file).filter(|_| seen.insert(file));
            if let Some(Asset::Font(font)) = asset.map(|asset| &asset.facts) {
                fits = size.add(font.bytes);
                let notes = font.dropped.iter().map(|dropped| dropped.hint());
                let notes = notes.map(|hint| format!("{place}: {file}: {hint}"));
                report.notes.extend(notes);
            }
        }
        if let Err(error) = fits {
            report.errors.push(error.message().to_owned());
        }
        report
    }
}

#[derive(Default)]
struct Size(u64);

impl Size {
    fn add(&mut self, bytes: u64) -> Result<(), AppError> {
        self.0 = self.0.saturating_add(bytes);
        if self.0 <= MAX_APP_FONT_BYTES as u64 {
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
        assert!(size.add(MAX_APP_FONT_BYTES as u64).is_ok());
        let over = size.add(1).unwrap_err();
        assert!(over.message().contains("use fewer fonts"), "{over}");
        assert!(size.add(0).is_err());
    }
}
