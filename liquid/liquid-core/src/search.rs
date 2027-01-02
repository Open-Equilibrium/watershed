use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

use crate::{BlockId, PageId};

pub const INDEX_VERSION: u32 = 15;

stored_words::stored_words! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub enum Found {
        Page = "page",
        Table = "table",
        Text = "text",
        Source = "source",
        Row = "row",
        Media = "media",
        View = "view",
        Comment = "comment",
        Link = "link",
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
    pub dates: Vec<std::ops::Range<usize>>,
}

pub fn search_words(query: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut start = 0;
    for (at, cluster) in query.grapheme_indices(true).chain([(query.len(), "")]) {
        if !cluster.chars().any(char::is_alphanumeric) {
            if at > start {
                words.push(query[start..at].to_lowercase());
            }
            start = at + cluster.len();
        }
    }
    words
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
            .is_some_and(|rest| rest.starts_with('#') || block.ends_with('/'))
}

fn pieces(paragraph: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = paragraph;
    while let Some((cut, _)) = rest.char_indices().nth(CHUNK_CHARS) {
        let mut at = None;
        for (index, cluster) in rest.grapheme_indices(true).skip(1) {
            if index > cut && at.is_some() {
                break;
            }
            if !cluster.chars().any(char::is_alphanumeric) {
                at = Some(index);
            }
        }
        let Some(at) = at else { break };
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
