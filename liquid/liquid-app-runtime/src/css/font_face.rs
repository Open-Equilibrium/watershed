use super::assets;
use super::sheet::Parser;
use super::tokens::{Failure, Token, failure, print, trimmed, words};
use serde_json::json;

const APP_FONTS_ALLOWED: bool = true;

fn app_fonts() -> Result<(), String> {
    match APP_FONTS_ALLOWED {
        true => Ok(()),
        false => Err(
            "@font-face is not supported; use a font installed on this computer, for example font-family: Georgia, serif"
                .into(),
        ),
    }
}

fn source(value: &[Token], folder: &str) -> Result<String, String> {
    let url = words(value).into_iter().find_map(|token| match token {
        Token::Url(url) => Some(url),
        _ => None,
    });
    let url = url.ok_or(
        "src needs url(\"./font.ttf\"); fonts installed on this computer need no @font-face",
    )?;
    let path = assets::locate(url, folder)?;
    let lower = path.to_ascii_lowercase();
    match lower.ends_with(".ttf") || lower.ends_with(".otf") {
        true => Ok(path),
        false => Err(format!(
            "{path}: fonts are .ttf or .otf files; convert .woff and .woff2 first"
        )),
    }
}

impl Parser<'_> {
    pub(super) fn font_face(&mut self, start: usize) -> Result<(), Failure> {
        app_fonts().or_else(|message| failure(start, message))?;
        let (mut family, mut file, mut weight, mut style) =
            (None, None, json!(null), json!("normal"));
        loop {
            self.scanner.skip_space()?;
            while self.scanner.eat(';') {
                self.scanner.skip_space()?;
            }
            if self.scanner.eat('}') {
                break;
            }
            let at = self.scanner.at;
            let head = print(&self.scanner.until(&[':', '}'])?);
            if !self.scanner.eat(':') {
                return failure(at, "@font-face is not closed");
            }
            let value = self.scanner.until(&[';', '}'])?;
            let value = trimmed(&value);
            match head.as_str() {
                "font-family" => {
                    family = Some(match value {
                        [Token::Text(name)] => name.clone(),
                        value => print(value),
                    })
                }
                "src" => {
                    let path = source(value, &self.folder);
                    let path = path.or_else(|message| failure(at, message))?;
                    let place = self.place(at);
                    self.sheet.urls.push((path.clone(), place));
                    file = Some(path);
                }
                "font-weight" => weight = json!(print(value)),
                "font-style" => style = json!(print(value)),
                "font-display" | "unicode-range" => {}
                other => {
                    return failure(
                        at,
                        format!(
                            "{other} is not supported in @font-face; use font-family, src, font-weight and font-style"
                        ),
                    );
                }
            }
        }
        let (Some(family), Some(file)) = (family, file) else {
            return failure(start, "@font-face needs font-family and src");
        };
        self.sheet
            .fonts
            .push(json!({"family": family, "file": file, "weight": weight, "style": style}));
        Ok(())
    }
}
