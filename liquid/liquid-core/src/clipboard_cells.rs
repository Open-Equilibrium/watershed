use std::collections::HashMap;

use crate::table_range::{OwnCells, OwnColumn};
use crate::{Error, Given, Limit};

pub const MAX_PASTED_ROWS: usize = 10_000;
pub const MAX_PASTED_CELLS: usize = 100_000;
pub const MAX_PASTED_BYTES: usize = 10 * 1024 * 1024;
const MAX_SPAN: usize = 1_000;
const MAX_UNCLOSED: usize = 1_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Clipboard {
    pub text: Option<String>,
    pub html: Option<String>,
    pub own: Option<String>,
}

pub(crate) fn limit(name: &'static str, value: usize) -> Error {
    Error::Limit(Limit { name, value })
}

pub(crate) fn one_change(rows: usize, width: usize) -> Result<(), Error> {
    if rows > MAX_PASTED_ROWS {
        return Err(limit("rows", MAX_PASTED_ROWS));
    }
    if rows.saturating_mul(width) > MAX_PASTED_CELLS {
        return Err(limit("cells", MAX_PASTED_CELLS));
    }
    Ok(())
}

fn few_bytes(clipboard: &Clipboard) -> Result<(), Error> {
    let parts = [&clipboard.own, &clipboard.html, &clipboard.text];
    let bytes = parts.into_iter().flatten().map(String::len).max();
    match bytes.is_some_and(|bytes| bytes > MAX_PASTED_BYTES) {
        true => Err(limit("bytes", MAX_PASTED_BYTES)),
        false => Ok(()),
    }
}

#[derive(Default)]
struct Sheet {
    rows: Vec<Vec<Given>>,
    width: usize,
}

impl Sheet {
    fn fits(&self, row: usize) -> Result<(), Error> {
        one_change(self.rows.len() + 1, self.width.max(row))
    }

    fn row(&mut self, row: Vec<Given>) -> Result<(), Error> {
        self.fits(row.len())?;
        self.width = self.width.max(row.len());
        self.rows.push(row);
        Ok(())
    }

    fn even(mut self) -> Vec<Vec<Given>> {
        for row in &mut self.rows {
            row.resize_with(self.width, Given::default);
        }
        self.rows
    }
}

#[derive(Default)]
pub(crate) struct Copied {
    pub(crate) rows: Vec<Vec<Given>>,
    pub(crate) columns: Vec<OwnColumn>,
    pub(crate) named: Option<bool>,
}

pub fn read_cells(clipboard: &Clipboard) -> Result<Vec<Vec<Given>>, Error> {
    Ok(copied(clipboard)?.rows)
}

pub fn holds_cells(clipboard: &Clipboard) -> bool {
    if few_bytes(clipboard).is_err() {
        return false;
    }
    let html = clipboard.html.as_deref().map(html_cells);
    let apart = match (&clipboard.own, html) {
        (Some(_), _) => true,
        (None, Some(Ok(html))) if !html.rows.is_empty() => html.alone,
        _ => {
            let text = clipboard.text.as_deref().unwrap_or_default();
            text_cells(text).is_ok_and(|sheet| {
                let even = |row: &Vec<Given>| row.len() == sheet.width;
                let first = |row: &Vec<Given>| !row[0].text.trim().is_empty();
                sheet.width > 1
                    && sheet.rows.len() > 1
                    && sheet.rows.iter().all(even)
                    && sheet.rows.iter().all(first)
            })
        }
    };
    apart && read_cells(clipboard).is_ok_and(|rows| rows.iter().map(Vec::len).sum::<usize>() > 1)
}

fn plain_rows(rows: Vec<Vec<Given>>) -> Copied {
    Copied {
        rows,
        ..Copied::default()
    }
}

pub(crate) fn copied(clipboard: &Clipboard) -> Result<Copied, Error> {
    few_bytes(clipboard)?;
    if let Some(own) = &clipboard.own
        && let Ok(read) = serde_json::from_str::<OwnCells>(own)
    {
        let mut sheet = Sheet::default();
        for row in read.rows {
            let cells = row.into_iter().map(|cell| Given {
                text: cell.text,
                exact: None,
                own: cell.cell,
                currency: cell.currency,
            });
            sheet.row(cells.collect())?;
        }
        let mut columns = read.columns;
        columns.truncate(sheet.width);
        return Ok(Copied {
            named: Some(read.named && columns.len() == sheet.width),
            columns,
            rows: sheet.even(),
        });
    }
    if let Some(html) = &clipboard.html {
        let rows = html_cells(html)?.rows;
        if !rows.is_empty() {
            return Ok(plain_rows(rows));
        }
    }
    let text = clipboard.text.as_deref().unwrap_or_default();
    Ok(plain_rows(text_cells(text)?.even()))
}

fn text_cells(text: &str) -> Result<Sheet, Error> {
    let mut sheet = Sheet::default();
    let mut rest = text;
    let mut row = Vec::new();
    let mut unclosed = 0;
    while !rest.is_empty() {
        let whole = (rest.starts_with('"') && unclosed < MAX_UNCLOSED).then(|| quoted(rest));
        unclosed += usize::from(matches!(whole, Some(None)));
        let (cell, left) = whole.flatten().unwrap_or_else(|| {
            let end = rest.find(['\t', '\n', '\r']).unwrap_or(rest.len());
            (rest[..end].to_owned(), &rest[end..])
        });
        row.push(Given::text(cell));
        sheet.fits(row.len())?;
        if let Some(left) = left.strip_prefix('\t') {
            rest = left;
            if left.is_empty() || left.starts_with(['\n', '\r']) {
                row.push(Given::default());
                rest = line_end(left).unwrap_or(left);
                sheet.row(std::mem::take(&mut row))?;
            }
            continue;
        }
        sheet.row(std::mem::take(&mut row))?;
        rest = line_end(left).unwrap_or(left);
    }
    Ok(sheet)
}

fn line_end(text: &str) -> Option<&str> {
    ["\r\n", "\n", "\r"]
        .iter()
        .find_map(|end| text.strip_prefix(end))
}

fn quoted(text: &str) -> Option<(String, &str)> {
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
            None => break,
        }
    }
    (rest.is_empty() || rest.starts_with(['\t', '\n', '\r'])).then_some((cell, rest))
}

struct Tag<'a> {
    name: String,
    closing: bool,
    attributes: &'a str,
}

fn tag(text: &str) -> Option<(Tag<'_>, &str)> {
    let inner = text.strip_prefix('<')?;
    let mut quote = None;
    let end = inner.char_indices().find(|(_, it)| {
        match quote {
            Some(open) if open == *it => quote = None,
            None if *it == '"' || *it == '\'' => quote = Some(*it),
            _ => {}
        }
        quote.is_none() && *it == '>'
    });
    let (inner, rest) = match end {
        Some((at, _)) => (&inner[..at], &inner[at + 1..]),
        None => return None,
    };
    let closing = inner.starts_with('/');
    let inner = inner.trim_start_matches('/');
    let name = inner.find(|it: char| it.is_whitespace() || it == '/');
    let (name, attributes) = inner.split_at(name.unwrap_or(inner.len()));
    let tag = Tag {
        name: name.to_ascii_lowercase(),
        closing,
        attributes,
    };
    Some((tag, rest))
}

fn attribute(attributes: &str, wanted: &str) -> Option<String> {
    let mut rest = attributes.trim_start_matches(|it: char| it.is_whitespace() || it == '/');
    while !rest.is_empty() {
        let end = rest
            .find(|it: char| it.is_whitespace() || it == '=')
            .unwrap_or(rest.len());
        let name = &rest[..end];
        rest = rest[end..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let open = after.chars().next().filter(|it| *it == '"' || *it == '\'');
            let (held, left) = match open {
                Some(quote) => after[1..].split_once(quote).unwrap_or((&after[1..], "")),
                None => after.split_at(after.find(char::is_whitespace).unwrap_or(after.len())),
            };
            (value, rest) = (held, left);
        }
        if name.eq_ignore_ascii_case(wanted) {
            return Some(plain(value));
        }
        rest = rest.trim_start_matches(|it: char| it.is_whitespace() || it == '/' || it == '=');
    }
    None
}

fn plain(text: &str) -> String {
    let mut found = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        found.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest[1..].char_indices().take(12).find(|(_, it)| *it == ';');
        let known = end.and_then(|(end, _)| Some((entity(&rest[1..=end])?, end + 2)));
        let (shown, taken) = known.unwrap_or(('&', 1));
        found.push(shown);
        rest = &rest[taken..];
    }
    found.push_str(rest);
    found
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let read = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => number.parse(),
        };
        return char::from_u32(read.ok()?).filter(|it| *it != '\0');
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "euro" => '€',
        "pound" => '£',
        "yen" => '¥',
        _ => return None,
    })
}

fn exact(attributes: &str, text: &str) -> Option<f64> {
    if let Some(number) = attribute(attributes, "x:num") {
        let number = if number.is_empty() { text } else { &number };
        return number.trim().parse().ok().filter(|it: &f64| it.is_finite());
    }
    let sheets = attribute(attributes, "data-sheets-value")?;
    let read: serde_json::Value = serde_json::from_str(&sheets).ok()?;
    (read["1"] == 3).then(|| read["3"].as_f64()).flatten()
}

struct Open<'a> {
    attributes: &'a str,
    text: String,
}

impl Open<'_> {
    fn write(&mut self, text: &str) {
        for part in plain(text).split_inclusive(|it: char| it.is_ascii_whitespace()) {
            let word = part.trim_end_matches(|it: char| it.is_ascii_whitespace());
            self.text.push_str(word);
            if word.len() < part.len() && !self.text.ends_with([' ', '\n']) {
                self.text.push(' ');
            }
        }
    }

    fn cell(self) -> Given {
        let lines = self.text.split('\n').map(|line| line.trim_matches(' '));
        let text = lines.collect::<Vec<_>>().join("\n");
        let text = text.trim_matches(['\n', ' ']).to_owned();
        let text = if text.trim().is_empty() {
            String::new()
        } else {
            text
        };
        Given {
            exact: exact(self.attributes, &text),
            ..Given::text(text)
        }
    }
}

#[derive(Default)]
struct Rows {
    sheet: Sheet,
    row: Option<Vec<Given>>,
    below: HashMap<usize, usize>,
}

impl Rows {
    fn covered(&mut self) {
        let at = self.sheet.rows.len();
        if let Some(row) = &mut self.row {
            while self.below.get(&row.len()).is_some_and(|end| *end > at) {
                row.push(Given::default());
            }
        }
    }

    fn cell(&mut self, open: Option<Open>) -> Result<(), Error> {
        let Some(open) = open else { return Ok(()) };
        let span = |name, most| {
            let span = attribute(open.attributes, name)?
                .trim()
                .parse::<u64>()
                .ok()?;
            Some((span.max(1) as usize).min(most))
        };
        let columns = span("colspan", MAX_SPAN).unwrap_or(1);
        let rows = span("rowspan", MAX_PASTED_ROWS).unwrap_or(1);
        self.row.get_or_insert_default();
        self.covered();
        let row = self.row.get_or_insert_default();
        let from = row.len();
        row.push(open.cell());
        row.extend((1..columns).map(|_| Given::default()));
        if rows > 1 {
            let end = self.sheet.rows.len() + rows;
            self.below
                .extend((from..from + columns).map(|at| (at, end)));
        }
        self.sheet.fits(from + columns)
    }

    fn end(&mut self) -> Result<(), Error> {
        self.covered();
        match self.row.take() {
            Some(row) => self.sheet.row(row),
            None => Ok(()),
        }
    }
}

struct HtmlCells {
    rows: Vec<Vec<Given>>,
    alone: bool,
}

fn html_cells(html: &str) -> Result<HtmlCells, Error> {
    let mut rows = Rows::default();
    let mut alone = true;
    let mut open: Option<Open> = None;
    let mut depth = 0;
    let mut ended = false;
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        match &mut open {
            Some(open) => open.write(&rest[..at]),
            None => alone = alone && plain(&rest[..at]).trim().is_empty(),
        }
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.split_once("-->").map_or("", |(_, after)| after);
            continue;
        }
        let Some((tag, after)) = tag(rest) else {
            break;
        };
        rest = after;
        match (tag.name.as_str(), tag.closing, depth) {
            ("script" | "style" | "title", false, _) => {
                let closes = |at: usize| {
                    let name = rest.as_bytes().get(at + 2..at + 2 + tag.name.len());
                    name.is_some_and(|name| name.eq_ignore_ascii_case(tag.name.as_bytes()))
                };
                let end = rest.match_indices("</").find(|(at, _)| closes(*at));
                rest = end.map_or("", |(end, _)| &rest[end..]);
            }
            ("table", false, 0) if ended => {
                alone = false;
                break;
            }
            ("table", false, _) => depth += 1,
            ("table", true, 1) => {
                rows.cell(open.take())?;
                rows.end()?;
                depth = 0;
                ended = true;
            }
            ("table", true, _) => depth = usize::saturating_sub(depth, 1),
            ("tr", closing, 1) => {
                rows.cell(open.take())?;
                rows.end()?;
                rows.row = (!closing).then(Vec::new);
            }
            ("td" | "th", closing, 1) => {
                rows.cell(open.take())?;
                open = (!closing).then_some(Open {
                    attributes: tag.attributes,
                    text: String::new(),
                });
            }
            ("br", ..) => {
                if let Some(open) = &mut open {
                    open.text.push('\n');
                }
            }
            _ => {}
        }
    }
    if !rest.starts_with('<') {
        match &mut open {
            Some(open) => open.write(rest),
            None => alone = alone && plain(rest).trim().is_empty(),
        }
    }
    rows.cell(open)?;
    rows.end()?;
    Ok(HtmlCells {
        rows: rows.sheet.even(),
        alone,
    })
}
