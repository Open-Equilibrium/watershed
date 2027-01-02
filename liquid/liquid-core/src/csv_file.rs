use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};

use crate::MAX_FIELDS;

pub const MAX_IMPORTED_ROWS: usize = 20_000;
pub const MAX_IMPORTED_CELLS: usize = 200_000;
const SEPARATORS: [char; 4] = ['\t', ';', '|', ','];
const NONE: char = '\0';
const RUN: [char; 11] = ['=', '+', '-', '@', '\t', '\r', '\n', '＝', '＋', '－', '＠'];
const SAMPLE: usize = 100;
const MAX_UNCLOSED: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvFile {
    pub rows: Vec<Vec<String>>,
    pub total: usize,
    pub separator: Option<char>,
    pub others: Vec<char>,
    pub unclosed: Option<usize>,
}

pub fn read_csv(bytes: &[u8], separator: Option<char>, most: usize) -> CsvFile {
    let whole = decode(bytes);
    let (named, text) = named_separator(&whole);
    let possible = match named {
        Some(named) => vec![named],
        None => possible(text),
    };
    let separator = separator.or(possible.first().copied());
    let mut records = Records::of(text, separator.unwrap_or(NONE));
    let (mut rows, mut total, mut cut, mut width) = (Vec::new(), 0, false, 0);
    while let Some(mut row) = records.next_filled(MAX_FIELDS + 1) {
        if !matches!(row.as_slice(), [cell] if cell.is_empty())
            && row.iter().all(|cell| cell.trim().is_empty())
        {
            continue;
        }
        total += 1;
        let wider = width.max(row.len());
        cut |= rows.len() == most || rows.len() * wider > MAX_IMPORTED_CELLS;
        if cut {
            continue;
        }
        row.iter_mut().for_each(let_run);
        width = wider;
        rows.push(row);
        if width > MAX_FIELDS {
            break;
        }
    }
    for row in &mut rows {
        row.resize_with(width, String::new);
    }
    let others = possible.into_iter().filter(|it| Some(*it) != separator);
    CsvFile {
        rows,
        total,
        separator,
        others: others.collect(),
        unclosed: records.open.map(|open| {
            let before = whole[..whole.len() - open.len()].replace("\r\n", "\n");
            before.matches(['\r', '\n']).count() + 1
        }),
    }
}

pub(crate) fn decode(bytes: &[u8]) -> String {
    let (encoding, mark) = Encoding::for_bom(bytes).unwrap_or_else(|| (unmarked(bytes), 0));
    let body = &bytes[mark..];
    encoding.decode_without_bom_handling(body).0.into_owned()
}

fn unmarked(bytes: &[u8]) -> &'static Encoding {
    let every = |from| bytes.iter().skip(from).step_by(2).take(SAMPLE);
    let empty = |from| every(from).filter(|byte| **byte == 0).count();
    let half = every(1).len().div_ceil(2).max(1);
    match (empty(0), empty(1)) {
        (0, high) if high >= half => UTF_16LE,
        (high, 0) if high >= half => UTF_16BE,
        _ if std::str::from_utf8(bytes).is_ok() => UTF_8,
        _ => WINDOWS_1252,
    }
}

fn named_separator(text: &str) -> (Option<char>, &str) {
    let line = text.split(['\r', '\n']).next().unwrap_or_default();
    let named = line.trim_matches('"').strip_prefix("sep=");
    let mut named = named.unwrap_or_default().chars();
    match (named.next(), named.next()) {
        (Some(named), None) if SEPARATORS.contains(&named) => {
            let rest = &text[line.len()..];
            (Some(named), line_end(rest).unwrap_or(rest))
        }
        _ => (None, text),
    }
}

fn possible(text: &str) -> Vec<char> {
    let widths = |separator| {
        let mut records = Records::of(text, separator);
        let mut widths = Vec::new();
        while let Some(row) = records.next_filled(MAX_FIELDS + 1) {
            widths.push(row.len());
            if widths.len() == SAMPLE || row.len() > MAX_FIELDS {
                break;
            }
        }
        (widths, records.unclosed)
    };
    let read = SEPARATORS.map(|separator| (separator, widths(separator)));
    let even = read.iter().filter(|(_, (widths, _))| {
        let first = widths.first().copied().unwrap_or_default();
        first > 1 && widths.iter().all(|width| *width == first)
    });
    let even: Vec<(char, usize)> = even.map(|(it, (_, unclosed))| (*it, *unclosed)).collect();
    if let Some(least) = even.iter().map(|(_, unclosed)| *unclosed).min() {
        let clean = even.into_iter().filter(|(_, unclosed)| *unclosed == least);
        return clean.map(|(separator, _)| separator).collect();
    }
    let split = |widths: &[usize]| widths.iter().filter(|width| **width > 1).count();
    let most = read
        .iter()
        .rev()
        .max_by_key(|(_, (widths, _))| split(widths));
    let most = most.filter(|(_, (widths, _))| {
        widths.first().is_some_and(|first| *first > 1) || 2 * split(widths) > widths.len()
    });
    most.map(|(separator, _)| *separator).into_iter().collect()
}

fn runs(text: &str, starts: bool) -> bool {
    let bare = text.trim_start_matches('\'');
    bare.starts_with(RUN) && (starts || bare.contains(['(', '|', '!', '[']))
}

fn pieces(cell: &str) -> impl Iterator<Item = (bool, &str)> {
    let pieces = cell.split_inclusive([';', '\t', '\r', '\n']);
    pieces.enumerate().map(|(at, piece)| (at == 0, piece))
}

fn let_run(cell: &mut String) {
    let held = |(starts, piece): (bool, &str)| match piece.strip_prefix('\'') {
        Some(rest) if runs(piece, starts) => rest.to_owned(),
        _ => piece.to_owned(),
    };
    if cell.contains('\'') {
        *cell = pieces(cell).map(held).collect();
    }
}

fn hold(cell: &str) -> String {
    let numeral = cell.strip_prefix(['+', '-']).is_some_and(|rest| {
        rest.chars()
            .all(|it| it.is_ascii_digit() || " .,()/-%".contains(it))
    });
    if numeral {
        return cell.to_owned();
    }
    let held = |(starts, piece): (bool, &str)| match runs(piece, starts) {
        true => format!("'{piece}"),
        false => piece.to_owned(),
    };
    pieces(cell).map(held).collect()
}

pub(crate) fn write_line(text: &mut String, cells: impl Iterator<Item = String>) {
    let mut cells = cells.enumerate().peekable();
    while let Some((at, cell)) = cells.next() {
        if at > 0 {
            text.push(',');
        }
        let cell = hold(&cell);
        if at == 0 && cell.is_empty() && cells.peek().is_none()
            || cell.contains(['"', ',', ';', '|', '\t', '\r', '\n'])
            || cell.trim() != cell
        {
            text.push('"');
            text.push_str(&cell.replace('"', "\"\""));
            text.push('"');
        } else {
            text.push_str(&cell);
        }
    }
    text.push_str("\r\n");
}

pub(crate) struct Records<'a> {
    rest: &'a str,
    separator: char,
    unclosed: usize,
    open: Option<&'a str>,
}

impl<'a> Records<'a> {
    pub(crate) fn of(text: &'a str, separator: char) -> Self {
        Self {
            rest: text,
            separator,
            unclosed: 0,
            open: None,
        }
    }

    pub(crate) fn next_filled(&mut self, most: usize) -> Option<Vec<String>> {
        while let Some(rest) = line_end(self.rest) {
            self.rest = rest;
        }
        self.next(most)
    }

    pub(crate) fn next(&mut self, most: usize) -> Option<Vec<String>> {
        if self.rest.is_empty() {
            return None;
        }
        let mut row = Vec::new();
        loop {
            let (cell, left) = self.cell();
            row.push(cell);
            if let Some(left) = left.strip_prefix(self.separator) {
                self.rest = left;
                if row.len() < most {
                    continue;
                }
                return Some(row);
            }
            self.rest = line_end(left).unwrap_or(left);
            return Some(row);
        }
    }

    fn cell(&mut self) -> (String, &'a str) {
        let ends = [self.separator, '\n', '\r'];
        if self.rest.starts_with('"') && self.unclosed < MAX_UNCLOSED {
            match quoted(self.rest) {
                Some(whole) if whole.1.is_empty() || whole.1.starts_with(ends) => return whole,
                Some(_) => {}
                None => {
                    self.open.get_or_insert(self.rest);
                }
            }
            self.unclosed += 1;
        }
        let end = self.rest.find(ends).unwrap_or(self.rest.len());
        (self.rest[..end].to_owned(), &self.rest[end..])
    }
}

fn line_end(text: &str) -> Option<&str> {
    ["\r\n", "\n", "\r"]
        .iter()
        .find_map(|end| text.strip_prefix(end))
}

pub(crate) fn quoted(text: &str) -> Option<(String, &str)> {
    let mut rest = text.strip_prefix('"')?;
    let mut cell = String::new();
    loop {
        let end = rest.find('"')?;
        cell.push_str(&rest[..end]);
        rest = &rest[end + 1..];
        match rest.strip_prefix('"') {
            Some(more) => {
                cell.push('"');
                rest = more;
            }
            None => return Some((cell, rest)),
        }
    }
}
