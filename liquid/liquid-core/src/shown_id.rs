use std::fmt;

use serde::{Deserialize, Serialize};

pub const MAX_PREFIX: usize = 10;
pub(crate) const MAX_NUMBER: u64 = (1 << 53) - 1;
const MAX_DIGITS: usize = 16;
const LONGEST: usize = MAX_PREFIX + 1 + MAX_DIGITS;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumberedId {
    pub prefix: String,
    pub number: Option<u64>,
    pub shared: bool,
    #[serde(default)]
    pub brought: bool,
}

impl NumberedId {
    pub(crate) fn kept(text: &str) -> Option<Self> {
        let (prefix, number) = readings(text).into_iter().next()?;
        Some(Self {
            prefix,
            number: Some(number),
            shared: false,
            brought: true,
        })
    }
}

impl fmt::Display for NumberedId {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.number {
            Some(number) => to.write_str(&written(&self.prefix, number)),
            None => write!(to, "{}-…", self.prefix),
        }
    }
}

pub(crate) fn written(prefix: &str, number: u64) -> String {
    format!("{prefix}-{number}")
}

pub(crate) fn allowed(prefix: &str) -> bool {
    prefix.len() <= MAX_PREFIX
        && prefix.starts_with(|first: char| first.is_ascii_uppercase())
        && prefix
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
}

pub(crate) fn number(digits: &str) -> Option<u64> {
    let plain = digits.len() <= MAX_DIGITS && digits.bytes().all(|byte| byte.is_ascii_digit());
    let number = plain.then(|| digits.parse().ok()).flatten()?;
    (1..=MAX_NUMBER).contains(&number).then_some(number)
}

pub(crate) fn readings(text: &str) -> Vec<(String, u64)> {
    let text = text.trim();
    if text.len() > LONGEST || !text.is_ascii() {
        return Vec::new();
    }
    let text = text.to_ascii_uppercase();
    let read = |prefix: &str, digits: &str| {
        let number = number(digits).filter(|_| allowed(prefix))?;
        Some((prefix.to_owned(), number))
    };
    if let Some((prefix, digits)) = text.split_once(['-', ' ']) {
        return read(prefix, digits).into_iter().collect();
    }
    (1..text.len().min(MAX_PREFIX + 1))
        .filter_map(|at| read(&text[..at], &text[at..]))
        .collect()
}

pub(crate) fn numbers_in(prefixes: &[impl AsRef<str>], text: &str) -> Vec<u64> {
    let readings = readings(text);
    let own = prefixes.iter().flat_map(|own| {
        let mine = readings.iter().filter(|(prefix, _)| prefix == own.as_ref());
        mine.map(|(_, number)| *number)
    });
    own.collect()
}

pub(crate) fn number_in(prefixes: &[impl AsRef<str>], text: &str) -> Option<u64> {
    numbers_in(prefixes, text).first().copied()
}

pub(crate) fn at_end(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let word = |end: usize| {
        let before = (0..end).rev().take(LONGEST);
        let held = before.take_while(|at| bytes[*at].is_ascii_alphanumeric());
        held.last()
    };
    let mut start = word(text.len())?;
    if bytes[start..].iter().all(u8::is_ascii_digit) {
        let between = start.checked_sub(1)?;
        start = word(between).filter(|_| matches!(bytes[between], b'-' | b' '))?;
    }
    let apart = |before: char| !before.is_alphanumeric() && before != '-';
    let found = &text[start..];
    (text[..start].chars().next_back().is_none_or(apart) && !readings(found).is_empty())
        .then_some(found)
}
