use crate::{
    AppError, Confinement, MAX_IMAGE_PIXELS, MAX_PICTURE_BYTES,
    error::{build, limit},
    font_check::{Dropped, rebuild_font},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

const PICTURES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];
const FONTS: &[&str] = &["ttf", "otf", "woff", "woff2"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Asset {
    Picture { width: u32, height: u32 },
    Font(FontFacts),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontFacts {
    pub bytes: u64,
    pub dropped: Vec<Dropped>,
    pub measures: Option<Measures>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Measures {
    pub zero: f64,
    pub ex: f64,
    pub cap: f64,
    pub wide: f64,
    pub ascent: f64,
    pub descent: f64,
    pub gap: f64,
    pub underline: f64,
    pub axes: [Option<[f64; 2]>; 3],
}

impl Eq for Measures {}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSource {
    #[serde(rename = "files")]
    pub texts: BTreeMap<String, String>,
    #[serde(default)]
    pub assets: BTreeMap<String, Asset>,
}

impl AppSource {
    pub fn has(&self, name: &str) -> bool {
        self.texts.contains_key(name) || self.assets.contains_key(name)
    }
}

impl From<BTreeMap<String, String>> for AppSource {
    fn from(texts: BTreeMap<String, String>) -> Self {
        let assets = BTreeMap::new();
        Self { texts, assets }
    }
}

fn ends_in(name: &str, kinds: &[&str]) -> bool {
    let end = name.rsplit('.').next().unwrap_or("");
    name.contains('.') && kinds.iter().any(|kind| kind.eq_ignore_ascii_case(end))
}

pub fn is_picture(name: &str) -> bool {
    ends_in(name, PICTURES)
}

pub fn is_font(name: &str) -> bool {
    ends_in(name, FONTS)
}

pub fn is_asset(name: &str) -> bool {
    is_picture(name) || is_font(name)
}

pub fn inspect(
    program: &Path,
    confinement: Confinement,
    name: &str,
    bytes: &[u8],
) -> Result<Asset, AppError> {
    if is_font(name) {
        let font = rebuild_font(program, confinement, bytes)?;
        return Ok(Asset::Font(FontFacts {
            bytes: font.bytes.len() as u64,
            dropped: font.dropped,
            measures: font.measures,
        }));
    }
    if !is_picture(name) {
        return Err(build(format!("{name} is not a picture or font")));
    }
    if bytes.len() > MAX_PICTURE_BYTES {
        return Err(limit(format!(
            "it is over the limit of {MAX_PICTURE_BYTES} bytes for one picture"
        )));
    }
    let (width, height) = size(bytes)
        .filter(|(width, height)| *width > 0 && *height > 0)
        .ok_or_else(|| build("it is not a readable PNG, JPEG, GIF or WebP picture"))?;
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err(limit(format!(
            "{width} × {height} is over the limit of {MAX_IMAGE_PIXELS} pixels for one picture"
        )));
    }
    Ok(Asset::Picture { width, height })
}

fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    let pair = |at: usize| Some([*bytes.get(at)?, *bytes.get(at + 1)?]);
    let big = |at| Some(u32::from(u16::from_be_bytes(pair(at)?)));
    let little = |at| Some(u32::from(u16::from_le_bytes(pair(at)?)));
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(((big(16)? << 16) | big(18)?, (big(20)? << 16) | big(22)?));
    }
    if bytes.starts_with(b"GIF8") {
        return Some((little(6)?, little(8)?));
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12)? == b"WEBP" {
        let long = |at: usize| Some(little(at)? | (u32::from(*bytes.get(at + 2)?) << 16));
        return match bytes.get(12..16)? {
            b"VP8X" => Some((long(24)? + 1, long(27)? + 1)),
            b"VP8L" if *bytes.get(20)? == 0x2f => {
                let bits = little(21)? | (little(23)? << 16);
                Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
            }
            b"VP8 " if bytes.get(23..26)? == b"\x9d\x01\x2a" => {
                Some((little(26)? & 0x3fff, little(28)? & 0x3fff))
            }
            _ => None,
        };
    }
    if !bytes.starts_with(b"\xff\xd8") {
        return None;
    }
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        while *bytes.get(at + 1)? == 0xff {
            at += 1;
        }
        let marker = *bytes.get(at + 1)?;
        if (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            return Some((big(at + 7)?, big(at + 5)?));
        }
        let length = big(at + 2).filter(|length| *length >= 2)?;
        at += 2 + length as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::{Asset, Measures, inspect, is_asset};
    use crate::{Confinement, MAX_PICTURE_BYTES};
    use std::path::Path;

    fn seen(name: &str, bytes: &[u8]) -> Result<Asset, String> {
        let nowhere = Path::new("/nowhere");
        let seen = inspect(nowhere, Confinement::Seatbelt, name, bytes);
        seen.map_err(|error| error.message().to_owned())
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend(width.to_be_bytes().into_iter().chain(height.to_be_bytes()));
        bytes
    }

    #[test]
    fn a_picture_is_known_by_its_content_and_bounded_by_its_dots_and_bytes() {
        let picture = |width, height| Ok(Asset::Picture { width, height });
        let gif = b"GIF89a\x03\0\x02\0";
        let jpeg = b"\xff\xd8\xff\xe0\0\x04ab\xff\xc0\0\x0b\x08\0\x05\0\x07";
        let filled = b"\xff\xd8\xff\xff\xe0\0\x04ab\xff\xff\xff\xc0\0\x0b\x08\0\x05\0\x07";
        let lossy = b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\x9d\x01\x2a\x06\0\x04\0";
        let mut lossless = b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f".to_vec();
        lossless.extend((8_u32 | (6 << 14)).to_le_bytes());
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X".to_vec();
        webp.extend([0; 8]);
        webp.extend([9, 0, 0, 4, 0, 0]);
        assert_eq!(seen("a.png", &png(4_096, 4_096)), picture(4_096, 4_096));
        assert_eq!(seen("a.GIF", gif), picture(3, 2));
        assert_eq!(seen("a.jpeg", jpeg), picture(7, 5));
        assert_eq!(seen("a.webp", &webp), picture(10, 5));
        assert_eq!(seen("a.jpg", filled), picture(7, 5));
        assert_eq!(seen("a.webp", lossy), picture(6, 4));
        assert_eq!(seen("a.webp", &lossless), picture(9, 7));
        let other = |bytes: &[u8], from: &[u8], to: &[u8]| {
            let at = bytes.windows(from.len()).position(|part| part == from);
            let mut bytes = bytes.to_vec();
            bytes[at.unwrap()..][..to.len()].copy_from_slice(to);
            bytes
        };
        let mut large = png(2, 2);
        large.resize(MAX_PICTURE_BYTES + 1, 0);
        for (bytes, part) in [
            (png(4_097, 4_096), "pixels"),
            (png(u32::MAX, u32::MAX), "pixels"),
            (png(0, 4), "not a readable"),
            (png(4, 4)[..20].to_vec(), "not a readable"),
            (b"not a png".to_vec(), "not a readable"),
            (b"<svg></svg>".to_vec(), "not a readable"),
            (b"\xff\xd8\xff\xe0\0\0".to_vec(), "not a readable"),
            (other(jpeg, b"\0\x04ab", b"\0\0\xff\xc0"), "not a readable"),
            (other(lossy, b"VP8 ", b"JUNK"), "not a readable"),
            (other(lossy, b"\x9d\x01", b"\0\0"), "not a readable"),
            (other(&lossless, b"\x2f", b"\0"), "not a readable"),
            (large, "bytes for one picture"),
        ] {
            let refused = seen("a.png", &bytes).unwrap_err();
            assert!(refused.contains(part), "{refused}");
        }
    }

    #[test]
    fn measures_are_read_only_as_finite_numbers() {
        let told = |zero: &str| {
            let rest = r#""ex":0.5,"cap":0.7,"wide":1,"ascent":0.8,"descent":0.2,"gap":0,"underline":0.05,"axes":[null,null,null]"#;
            serde_json::from_str::<Measures>(&format!("{{\"zero\":{zero},{rest}}}"))
        };
        assert!(told("0.6").is_ok());
        for wrong in ["1e999", "null", "NaN"] {
            assert!(told(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn only_pictures_and_fonts_are_kept_as_bytes() {
        for name in ["a.png", "in/b.JPG", "c.webp", "d.woff2", "e.otf"] {
            assert!(is_asset(name), "{name}");
        }
        for name in ["a.svg", "a.ts", "png", "a.png.ts", ""] {
            assert!(!is_asset(name), "{name}");
        }
        assert!(seen("a.svg", b"<svg/>").is_err());
    }
}
