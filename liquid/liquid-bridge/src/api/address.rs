use flutter_rust_bridge::frb;
use url::{Position, Url};

const LONGEST_HOST: usize = 253;
const LONGEST_LABEL: usize = 63;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeWebAddress {
    pub before: String,
    pub host: String,
    pub after: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeUnread {
    NotWeb,
    Unreadable,
}

#[frb(sync)]
pub fn web_address(text: String) -> Result<BridgeWebAddress, BridgeUnread> {
    let text = text.trim_matches(|sign| sign <= ' ');
    let (scheme, rest) = text.split_once(':').ok_or(BridgeUnread::NotWeb)?;
    if !["http", "https"].contains(&scheme.to_ascii_lowercase().as_str()) {
        return Err(BridgeUnread::NotWeb);
    }
    let written = rest.strip_prefix("//").unwrap_or_default();
    let written = written.split(['/', '?', '#']).next().unwrap_or_default();
    if written.is_empty() || written.contains('\\') {
        return Err(BridgeUnread::Unreadable);
    }
    let read = Url::parse(text).map_err(|_| BridgeUnread::Unreadable)?;
    let host = &read[Position::BeforeHost..Position::AfterHost];
    if !host.starts_with('[') && !named(host) {
        return Err(BridgeUnread::Unreadable);
    }
    Ok(BridgeWebAddress {
        before: escaped(&read[..Position::BeforeHost]),
        host: host.to_owned(),
        after: escaped(&read[Position::AfterHost..]),
    })
}

fn named(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    host.len() <= LONGEST_HOST
        && host.split('.').all(|label| {
            let ends = label.starts_with('-') || label.ends_with('-');
            let letters = |sign: char| sign.is_ascii_alphanumeric() || "-_".contains(sign);
            (1..=LONGEST_LABEL).contains(&label.len()) && !ends && label.chars().all(letters)
        })
}

fn escaped(part: &str) -> String {
    let mut escaped = String::with_capacity(part.len());
    for (at, sign) in part.char_indices() {
        let code = part.as_bytes().get(at + 1..at + 3);
        let plain = match sign {
            '%' => code.is_some_and(|code| code.iter().all(u8::is_ascii_hexdigit)),
            _ => sign.is_ascii_alphanumeric() || "-._~:/?#@!$&'()*+,;=".contains(sign),
        };
        if plain {
            escaped.push(sign);
        } else {
            let mut bytes = [0; 4];
            for byte in sign.encode_utf8(&mut bytes).bytes() {
                escaped.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    escaped
}
