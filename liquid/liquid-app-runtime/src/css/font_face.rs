use super::assets;
use super::sheet::Parser;
use super::tokens::{Failure, Token, failure, print, trimmed, words};
use serde_json::json;

fn source(value: &[Token], folder: &str) -> Result<String, String> {
    let words = words(value);
    let urls = words.iter().filter_map(|token| match token {
        Token::Url(url) => Some(url),
        _ => None,
    });
    let font = urls.clone().find(|url| assets::is_font(url));
    let url = font.or(urls.clone().next()).ok_or(
        "src needs url(\"./font.ttf\"); fonts installed on this computer need no @font-face",
    )?;
    let path = assets::locate(url, folder)?;
    match assets::is_font(&path) {
        true => Ok(path),
        false => Err(format!(
            "{path}: fonts are .woff2, .woff, .ttf or .otf files"
        )),
    }
}

impl Parser<'_> {
    pub(super) fn font_face(&mut self, start: usize) -> Result<(), Failure> {
        let (mut family, mut source_at, mut weight, mut style) =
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
                    self.sheet.urls.push((path.clone(), place.clone()));
                    source_at = Some((path, place));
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
        let (Some(family), Some((file, place))) = (family, source_at) else {
            return failure(start, "@font-face needs font-family and src");
        };
        self.sheet.fonts.push(json!({
            "family": family, "file": file, "weight": weight, "style": style, "place": place,
        }));
        Ok(())
    }
}
