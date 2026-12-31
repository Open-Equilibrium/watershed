use serde::{Deserialize, Serialize};

use crate::{BlockId, PageId};

pub const INDEX_VERSION: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Found {
    Page,
    Table,
    Text,
    Source,
    Row,
    Media,
    View,
    Comment,
    Link,
}

impl Found {
    pub fn key(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Table => "table",
            Self::Text => "text",
            Self::Source => "source",
            Self::Row => "row",
            Self::Media => "media",
            Self::View => "view",
            Self::Comment => "comment",
            Self::Link => "link",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexEntry {
    pub page: Option<PageId>,
    pub table: Option<BlockId>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexMatch {
    pub id: String,
    pub page: Option<PageId>,
    pub table: Option<BlockId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexWrite {
    pub found: Found,
    pub id: String,
    pub entry: Option<IndexEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub found: Found,
    pub id: String,
    pub page: Option<PageId>,
    pub text: String,
    pub shown_id: Option<String>,
}

pub fn search_words(query: &str) -> Vec<String> {
    query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

pub(crate) fn matches(words: &[String], text: &str) -> bool {
    let held = search_words(text);
    words
        .iter()
        .all(|word| held.iter().any(|held| held.starts_with(word.as_str())))
}

pub(crate) fn weight<'a>(words: &[String], texts: impl Iterator<Item = &'a str>) -> f64 {
    let mut best = vec![0.0_f64; words.len()];
    for text in texts {
        let held = search_words(text);
        let length = 0.3 + held.len() as f64 / 200.0;
        for (best, word) in best.iter_mut().zip(words) {
            let times = held
                .iter()
                .filter(|held| held.starts_with(word.as_str()))
                .count() as f64;
            *best = best.max(times / (times + length));
        }
    }
    best.iter().sum()
}

const CHUNK_CHARS: usize = 1000;

pub fn block_of(row: &str) -> &str {
    row.split('#').next().unwrap_or(row)
}

pub fn is_chunk_of(row: &str, block: &str) -> bool {
    row == block
        || row
            .strip_prefix(block)
            .is_some_and(|rest| rest.starts_with('#'))
}

fn pieces(paragraph: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = paragraph;
    while let Some((cut, _)) = rest.char_indices().nth(CHUNK_CHARS) {
        let at = rest[..cut]
            .rfind(char::is_whitespace)
            .filter(|&at| at > 0)
            .unwrap_or(cut);
        pieces.push(&rest[..at]);
        rest = rest[at..].trim_start();
    }
    pieces.push(rest);
    pieces
}

pub(crate) fn section_chunks(text: &str) -> Vec<String> {
    let mut chunks: Vec<String> = Vec::new();
    for piece in text.split('\n').flat_map(pieces) {
        if piece.is_empty() {
            continue;
        }
        match chunks.last_mut() {
            Some(last) if last.chars().count() + 1 + piece.chars().count() <= CHUNK_CHARS => {
                last.push('\n');
                last.push_str(piece);
            }
            _ => chunks.push(piece.to_string()),
        }
    }
    chunks
}
