use super::tokens::Token;
use crate::asset;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::hash::{DefaultHasher, Hash, Hasher};

const DRAWING: &str = "data:image/svg+xml";
pub const WRITTEN: &str = "data:";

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

pub fn drawings(value: &[Token], found: &mut impl FnMut(String, &str)) {
    for token in value {
        match token {
            Token::Url(url) => written(url, found),
            Token::Function(name, inner) if name.ends_with("image-set") => {
                for token in inner {
                    if let Token::Text(url) = token {
                        written(url, found);
                    }
                }
                drawings(inner, found);
            }
            token => drawings(token.inner(), found),
        }
    }
}

fn written(url: &str, found: &mut impl FnMut(String, &str)) {
    if url.trim().to_ascii_lowercase().starts_with(DRAWING) {
        found(name_of(url), url);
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
        bytes = STANDARD
            .decode(&bytes)
            .map_err(|_| "a data: drawing is not readable as base64")?;
    }
    String::from_utf8(bytes).map_err(|_| "a data: drawing is not UTF-8".into())
}
