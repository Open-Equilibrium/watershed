use crate::MAX_IMAGE_PIXELS;

const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg"];
const FONTS: &[&str] = &["ttf", "otf", "woff", "woff2"];

fn extension(name: &str) -> String {
    name.rsplit('.').next().unwrap_or("").to_ascii_lowercase()
}

pub fn is_asset(name: &str) -> bool {
    IMAGES.contains(&extension(name).as_str()) || is_font(name)
}

pub fn is_font(name: &str) -> bool {
    FONTS.contains(&extension(name).as_str())
}

pub fn decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut bits) = (0_u32, 0);
    for byte in text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace() && *byte != b'=')
    {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        held = (held << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
        }
    }
    Some(bytes)
}

pub fn check(name: &str, text: &str) -> Result<(), String> {
    let kind = extension(name);
    if kind == "svg" {
        return super::svg::parse(text).map(|_| ());
    }
    let bytes = decode(text).ok_or_else(|| format!("a .{kind} file is stored as base64 text"))?;
    if is_font(name) {
        let fine = [&b"\0\x01\0\0"[..], b"OTTO", b"true", b"wOFF", b"wOF2"]
            .iter()
            .any(|magic| bytes.starts_with(magic));
        return if fine {
            Ok(())
        } else {
            Err(format!("it is not a .{kind} font"))
        };
    }
    let (width, height) =
        size(&bytes).ok_or_else(|| format!("it is not a readable .{kind} image"))?;
    if width * height > MAX_IMAGE_PIXELS {
        return Err(format!(
            "{width} × {height} is over the limit of {MAX_IMAGE_PIXELS} pixels for one image"
        ));
    }
    Ok(())
}

fn size(bytes: &[u8]) -> Option<(u64, u64)> {
    let big = |at: usize| {
        Some(u64::from(u16::from_be_bytes([
            *bytes.get(at)?,
            *bytes.get(at + 1)?,
        ])))
    };
    let little = |at: usize| {
        Some(u64::from(u16::from_le_bytes([
            *bytes.get(at)?,
            *bytes.get(at + 1)?,
        ])))
    };
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(((big(16)? << 16) | big(18)?, (big(20)? << 16) | big(22)?));
    }
    if bytes.starts_with(b"GIF8") {
        return Some((little(6)?, little(8)?));
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12)? == b"WEBP" {
        let long = |at: usize| Some(little(at)? | (u64::from(*bytes.get(at + 2)?) << 16));
        return match bytes.get(12..16)? {
            b"VP8X" => Some((long(24)? + 1, long(27)? + 1)),
            b"VP8L" => {
                let bits = little(21)? | (little(23)? << 16);
                Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
            }
            _ => Some((little(26)? & 0x3fff, little(28)? & 0x3fff)),
        };
    }
    if !bytes.starts_with(b"\xff\xd8") {
        return None;
    }
    let mut at = 2;
    loop {
        let marker = *bytes.get(at + 1)?;
        if (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            return Some((big(at + 7)?, big(at + 5)?));
        }
        at += 2 + big(at + 2)? as usize;
    }
}

pub fn locate(url: &str, folder: &str) -> Result<String, String> {
    let lower = url.trim().to_ascii_lowercase();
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
