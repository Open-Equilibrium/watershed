use super::tokens::Token;
use crate::asset;
use base64::{
    Engine as _, alphabet,
    engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig},
};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

const DRAWING: &str = "data:image/svg+xml";
pub const WRITTEN: &str = "data:";
const FORGIVING: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_allow_trailing_bits(true)
        .with_decode_padding_mode(DecodePaddingMode::RequireNone),
);

pub fn is_asset(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".svg") || asset::is_asset(name)
}

pub fn locate(url: &str, folder: &str) -> Result<String, String> {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with(DRAWING) {
        return Ok(name_of(url));
    }
    if lower.contains("://")
        || lower.starts_with("//")
        || lower.starts_with("data:")
        || lower.starts_with('/')
    {
        return Err(format!(
            "url({url}): Apps have no internet access; use one of the App's own files, for example url(\"./photo.png\")"
        ));
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in url.trim().split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts
                    .pop()
                    .ok_or_else(|| format!("url({url}) leaves the App's files"))?;
            }
            part => parts.push(part),
        }
    }
    Ok(parts.join("/"))
}

fn name_of(url: &str) -> String {
    let mut hasher = DefaultHasher::new();
    url.trim().hash(&mut hasher);
    format!("{WRITTEN}{:016x}.svg", hasher.finish())
}

#[derive(Debug)]
pub struct Drawing {
    pub url: String,
    pub place: String,
    pub is_drawn: bool,
}

pub type Drawings = BTreeMap<String, Drawing>;

pub fn collect(name: &str, value: &[Token], place: &str, found: &mut Drawings) {
    drawings(value, name.starts_with("--"), &mut |url, is_drawn| {
        if url.trim().to_ascii_lowercase().starts_with(DRAWING) {
            let held = Drawing {
                url: url.to_owned(),
                place: place.to_owned(),
                is_drawn,
            };
            keep(found, name_of(url), held);
        }
    });
}

pub fn keep(found: &mut Drawings, name: String, held: Drawing) {
    let known = found.get(&name).map(|known| known.is_drawn);
    if known.is_none_or(|is_drawn| held.is_drawn && !is_drawn) {
        found.insert(name, held);
    }
}

fn drawings(value: &[Token], is_set: bool, found: &mut impl FnMut(&str, bool)) {
    for token in value {
        match token {
            Token::Url(url) => found(url, true),
            Token::Text(url) if is_set => found(url, false),
            Token::Function(name, inner) if name.ends_with("image-set") => {
                for token in inner {
                    if let Token::Text(url) = token {
                        found(url, true);
                    }
                }
                drawings(inner, true, found);
            }
            token => drawings(token.inner(), is_set, found),
        }
    }
}

pub fn drawing(url: &str) -> Result<String, String> {
    let (head, held) = url
        .trim()
        .split_once(',')
        .ok_or("a data: drawing has a comma before its <svg>")?;
    let held = held.split_once('#').map_or(held, |(before, _)| before);
    let mut bytes = Vec::with_capacity(held.len());
    let mut rest = held.as_bytes();
    while let [byte, after @ ..] = rest {
        let hex = |at: usize| {
            after
                .get(at)
                .and_then(|digit| char::from(*digit).to_digit(16))
        };
        match (byte, hex(0), hex(1)) {
            (b'%', Some(high), Some(low)) => {
                bytes.push((high * 16 + low) as u8);
                rest = &after[2..];
            }
            _ => {
                bytes.push(*byte);
                rest = after;
            }
        }
    }
    if head.trim_end().to_ascii_lowercase().ends_with("base64") {
        bytes.retain(|byte| !byte.is_ascii_whitespace());
        if bytes.len().is_multiple_of(4) {
            let padding = bytes.iter().rev().take(2).take_while(|byte| **byte == b'=');
            bytes.truncate(bytes.len() - padding.count());
        }
        bytes = FORGIVING
            .decode(&bytes)
            .map_err(|_| "a data: drawing is not readable as base64")?;
    }
    String::from_utf8(bytes).map_err(|_| "a data: drawing is not UTF-8".into())
}
