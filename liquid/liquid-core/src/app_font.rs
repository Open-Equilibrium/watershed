use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use liquid_app_runtime::{AppError, AppErrorKind, MAX_APP_FONTS, RebuiltFont, rebuild_font};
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
}

fn too_many() -> AppError {
    AppError::new(
        AppErrorKind::Limit,
        format!(
            "an App has at most {MAX_APP_FONTS} @font-face rules; use fewer weights and styles"
        ),
    )
}
