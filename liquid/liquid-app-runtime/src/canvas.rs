use crate::css::{Screen, Surroundings};
use crate::{
    AppError, MAX_CSS_BLUR, MAX_CSS_LIST, MAX_CSS_STOPS, MAX_DRAW_COMMANDS, MAX_DRAW_PIXEL_BYTES,
    MAX_DRAW_PIXELS, MAX_PENDING_DRAW_COMMANDS, css,
    error::{limit, run},
    look::Look,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use flate2::{Compression, write::ZlibEncoder};
use serde_json::{Value, json};
use std::{collections::HashMap, io::Write as _};

const KNOWN_COLOURS: usize = 4_096;
const KNOWN_FONTS: usize = 256;
const NOT_A_NUMBER: &str = "a <canvas> command got a value that is not a finite number";

#[derive(Clone, Copy, Default)]
pub struct Weight {
    pub commands: usize,
    pub bytes: usize,
    pub reads: bool,
}

impl Weight {
    pub fn and(self, other: Self) -> Self {
        Self {
            commands: self.commands + other.commands,
            bytes: self.bytes + other.bytes,
            reads: self.reads || other.reads,
        }
    }

    pub fn less(self, other: Self) -> Self {
        Self {
            commands: self.commands - other.commands,
            bytes: self.bytes - other.bytes,
            reads: self.reads,
        }
    }

    pub fn heavy(self) -> bool {
        self.commands > MAX_PENDING_DRAW_COMMANDS || self.bytes > MAX_DRAW_PIXEL_BYTES
    }
}

#[derive(Default)]
pub struct Canvas {
    colours: HashMap<String, Option<u32>>,
    fonts: HashMap<String, Value>,
    screen: Option<Screen>,
    pub plain: bool,
}

impl Canvas {
    pub fn theme(&mut self, screen: Screen) {
        if self.screen != Some(screen) {
            self.screen = Some(screen);
            self.fonts.clear();
            self.colours.clear();
        }
    }

    pub fn check(&mut self, draw: &mut Value, look: &Look) -> Result<Weight, AppError> {
        let Some(list) = draw.as_array_mut() else {
            return Err(run("a <canvas> draw function draws on its first argument"));
        };
        let (mut at, mut commands) = (0, 0);
        let (mut pixels, mut bytes) = (0, 0);
        let (mut aside, mut reads) = (false, false);
        while at < list.len() {
            commands += 1;
            if commands > MAX_DRAW_COMMANDS {
                return Err(limit(format!(
                    "a <canvas> frame has more than {MAX_DRAW_COMMANDS} commands"
                )));
            }
            let code = list[at].as_u64().unwrap_or(0);
            let count = arity(code).ok_or_else(|| run("a <canvas> frame is not readable"))?;
            let args = at + 1..at + 1 + count;
            let Some(args) = list.get_mut(args) else {
                return Err(run("a <canvas> frame ends early"));
            };
            let outlines = matches!(code, 21 | 28..=32 | 42..=44);
            if aside != matches!(code, 53..=55) && !(aside && outlines) {
                return Err(run("a <canvas> frame is not readable"));
            }
            match code {
                52 => aside = true,
                54 => {
                    numbers(args)?;
                    aside = false;
                }
                55 if !args[0].is_string() => {
                    return Err(run("new Path2D() takes the text of an SVG path"));
                }
                55 => {}
                1 | 2 if args[0].is_object() => self.gradient(&mut args[0])?,
                1 | 2 | 11 => self.colour(&mut args[0])?,
                5..=9 | 12 if !args[0].is_string() => {
                    return Err(run("a <canvas> setting such as font or lineCap is text"));
                }
                5 => self.font(&mut args[0], look),
                6..=9 | 12 => {}
                10 => {
                    let blur = args[0].as_f64().ok_or_else(|| run(NOT_A_NUMBER))?;
                    args[0] = json!(blur.clamp(0.0, MAX_CSS_BLUR));
                }
                45 | 46 => numbers(&args[1..])?,
                47 => {
                    let name = args[0].as_str().unwrap_or("");
                    if name.to_ascii_lowercase().ends_with(".svg") {
                        return Err(run("drawImage takes no SVG file; show it in <img>"));
                    }
                    args[0] = json!(look.file(name)?);
                    numbers(&args[1..])?;
                }
                57 if args[0].is_i64() => {
                    reads = true;
                    numbers(args)?;
                }
                57 => return Err(run("a <canvas> frame is not readable")),
                48 => {
                    let dashes = args[0].as_array().map(Vec::as_slice).unwrap_or_default();
                    if dashes.len() > MAX_CSS_LIST {
                        return Err(limit(format!(
                            "setLineDash() takes at most {MAX_CSS_LIST} lengths"
                        )));
                    }
                    numbers(dashes)?;
                }
                51 => {
                    numbers(&args[..4])?;
                    let [width, height] =
                        [2, 3].map(|side| args[side].as_u64().unwrap_or(u64::MAX));
                    pixels = width.saturating_mul(height).saturating_add(pixels);
                    bytes += args[4].as_str().map_or(usize::MAX - bytes, str::len);
                    if pixels > MAX_DRAW_PIXELS || bytes > MAX_DRAW_PIXEL_BYTES {
                        return Err(limit(format!(
                            "putImageData() puts at most {MAX_DRAW_PIXELS} pixels and {MAX_DRAW_PIXEL_BYTES} packed bytes on a <canvas> at once; make the image smaller and scale the canvas with CSS"
                        )));
                    }
                }
                _ => numbers(args)?,
            }
            at += 1 + count;
        }
        if aside {
            return Err(run("a <canvas> frame ends early"));
        }
        Ok(Weight {
            commands: commands + 1,
            bytes,
            reads,
        })
    }

    fn font(&mut self, value: &mut Value, look: &Look) {
        if self.plain {
            return;
        }
        let text = value.as_str().unwrap_or_default();
        let screen = self.screen.unwrap_or(Surroundings::default().screen());
        if self.fonts.len() >= KNOWN_FONTS {
            self.fonts.clear();
        }
        let known = self.fonts.entry(text.to_owned());
        let known = known.or_insert_with(|| json!(css::font(text, &look.styles, screen)));
        *value = known.clone();
    }

    fn gradient(&mut self, gradient: &mut Value) -> Result<(), AppError> {
        numbers(gradient["line"].as_array().map_or(&[], Vec::as_slice))?;
        let stops = gradient["stops"].as_array_mut();
        let stops = stops.map(Vec::as_mut_slice).unwrap_or_default();
        if stops.len() > MAX_CSS_STOPS {
            return Err(limit(format!(
                "a gradient has at most {MAX_CSS_STOPS} stops"
            )));
        }
        for stop in stops {
            let Some([at, colour]) = stop.as_array_mut().map(Vec::as_mut_slice) else {
                return Err(run("addColorStop() takes a place from 0 to 1 and a colour"));
            };
            numbers(std::slice::from_ref(at))?;
            self.colour(colour)?;
        }
        Ok(())
    }

    fn colour(&mut self, value: &mut Value) -> Result<(), AppError> {
        let Some(text) = value.as_str() else {
            return Err(run("a <canvas> colour is text, for example \"#ff8800\""));
        };
        let known = match self.colours.get(text) {
            Some(known) => *known,
            None => {
                if self.colours.len() >= KNOWN_COLOURS {
                    self.colours.clear();
                }
                let known = css::colour(text, self.screen.is_some_and(|screen| screen.dark));
                self.colours.insert(text.to_owned(), known);
                known
            }
        };
        let known = known.ok_or_else(|| run(format!("{text} is not a colour a <canvas> can use")));
        let known = known?;
        if !self.plain {
            *value = json!(known);
        }
        Ok(())
    }
}

pub fn packed(pixels: &[u8]) -> String {
    let mut packing = ZlibEncoder::new(Vec::new(), Compression::fast());
    let whole = packing.write_all(pixels).and_then(|()| packing.finish());
    STANDARD.encode(whole.unwrap_or_default())
}

fn numbers(values: &[Value]) -> Result<(), AppError> {
    match values.iter().all(Value::is_number) {
        true => Ok(()),
        false => Err(run(NOT_A_NUMBER)),
    }
}

fn arity(code: u64) -> Option<usize> {
    const CALLS: [usize; 16] = [0, 0, 0, 0, 0, 4, 4, 4, 4, 2, 2, 4, 6, 2, 1, 2];
    match code {
        1..=13 => Some(1),
        20..=35 => Some(CALLS[code as usize - 20]),
        40 | 48 | 54 | 55 => Some(1),
        41 | 50 | 52 | 56 => Some(0),
        42 | 49 | 53 => Some(6),
        43 => Some(8),
        44 | 47 | 51 | 57 => Some(5),
        45 | 46 => Some(3),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::Canvas;
    use crate::look::Look;
    use serde_json::{Value, json};

    fn checked(mut frame: Value) -> Result<(), String> {
        let checked = Canvas::default().check(&mut frame, &Look::default());
        checked.map(|_| ()).map_err(|error| error.to_string())
    }

    #[test]
    fn a_path_of_its_own_holds_only_outlines_and_ends() {
        let part = [53, 1, 0, 0, 1, 0, 0];
        let frame = |inner: &[Value], end: &[u8]| {
            let mut frame = vec![json!(52)];
            frame.extend(part.iter().map(|code| json!(code)));
            frame.extend(inner.iter().cloned());
            frame.extend(end.iter().map(|code| json!(code)));
            json!(frame)
        };
        let text = [json!(55), json!("M0 0L9 9")];
        assert_eq!(checked(frame(&text, &[54, 0])), Ok(()));
        for (bad, hint) in [
            (frame(&text, &[]), "ends early"),
            (
                frame(&[json!(55), json!(4)], &[54, 0]),
                "the text of an SVG path",
            ),
            (frame(&[json!(23)], &[54, 0]), "not readable"),
            (json!([53, 1, 0, 0, 1, 0, 0]), "not readable"),
            (json!([54, 0]), "not readable"),
        ] {
            let refusal = checked(bad.clone()).expect_err("refused");
            assert!(refusal.contains(hint), "{bad}: {refusal}");
        }
    }
}
