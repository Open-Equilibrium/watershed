use meta_harness_core::FileChange;
use std::cmp::Reverse;

use liquid_core::DiffLine;

use crate::api::events::BridgeFileChange;

const SHOWN_UNITS: usize = 1000;

const WIDEST: usize = 8;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeDiffLines {
    pub text: String,
    pub ends: Vec<u32>,
    pub before: Vec<u32>,
    pub after: Vec<u32>,
    pub widest: Vec<u32>,
    pub columns: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFileLines {
    pub file: BridgeFileChange,
    pub lines: BridgeDiffLines,
}

#[flutter_rust_bridge::frb(sync)]
pub fn differing_lines(before: String, after: String) -> BridgeDiffLines {
    BridgeDiffLines::of(&liquid_core::differing_lines(&before, &after))
}

impl BridgeDiffLines {
    pub(crate) fn of(lines: &[DiffLine]) -> Self {
        let mut packed = Self::default();
        let mut end = 0;
        let mut widths = Vec::with_capacity(lines.len());
        for line in lines {
            packed.text.push_str(&line.text);
            end += line.text.encode_utf16().count();
            packed.ends.push(number(end));
            packed.before.push(line.before.unwrap_or(0));
            packed.after.push(line.after.unwrap_or(0));
            widths.push(widths_of(&line.text));
        }
        let columns = widths.iter().map(|(_, columns)| *columns).max();
        packed.columns = number(columns.unwrap_or(0));
        packed.widest = widest(&widths, |(units, _)| *units);
        packed
            .widest
            .extend(widest(&widths, |(_, columns)| *columns));
        packed.widest.sort_unstable();
        packed.widest.dedup();
        packed
    }
}

fn number(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn widths_of(text: &str) -> (usize, usize) {
    let mut units = text.encode_utf16();
    let columns = |unit: u16| if unit < 0x80 { 1 } else { 2 };
    let shown = units.by_ref().take(SHOWN_UNITS);
    let (length, wide) = shown.fold((0, 0), |(length, wide), unit| {
        (length + 1, wide + columns(unit))
    });
    match units.next() {
        Some(_) => (length + 1, wide + 2),
        None => (length, wide),
    }
}

fn widest(widths: &[(usize, usize)], width: impl Fn(&(usize, usize)) -> usize) -> Vec<u32> {
    let mut lines: Vec<usize> = (0..widths.len()).collect();
    lines.sort_by_key(|&line| Reverse(width(&widths[line])));
    lines.truncate(WIDEST);
    lines.into_iter().map(number).collect()
}

pub(crate) fn status_of(patch: &str) -> FileChange {
    let says = |header: &str| patch.contains(header);
    match (says("\nnew file mode"), says("\ndeleted file mode")) {
        (true, false) => FileChange::Added,
        (false, true) => FileChange::Deleted,
        _ if says("\nrename from ") => FileChange::Renamed,
        _ => FileChange::Modified,
    }
}

#[flutter_rust_bridge::frb(sync)]
pub fn complete_diff(before: String, after: String) -> BridgeDiffLines {
    let context = before.len().max(after.len());
    BridgeDiffLines::of(&liquid_core::changed_lines(&before, &after, context))
}
