mod archive;
mod parts;

use crate::{Cell, Field, NumberFormat, NumberStyle, Row, Value};
use archive::Part;
use std::fmt::Write;

pub(crate) struct Workbook {
    name: String,
    sheet: Part,
    columns: Vec<String>,
    formats: Vec<String>,
    line: String,
}

fn forbidden(c: char) -> bool {
    matches!(c,'\0'..='\u{8}'|'\u{b}'|'\u{c}'|'\u{e}'..='\u{1f}'|'\u{fffe}'|'\u{ffff}')
}

fn escape(out: &mut String, text: &str) {
    for (at, c) in text.char_indices() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '_' if text.as_bytes().get(at + 1..at + 7).is_some_and(|s| {
                matches!(s[0], b'x' | b'X')
                    && s[1..5].iter().all(u8::is_ascii_hexdigit)
                    && s[5] == b'_'
            }) =>
            {
                out.push_str("_x005F_")
            }
            '\r' => out.push_str("_x000D_"),
            c if forbidden(c) => {
                let _ = write!(out, "_x{:04X}_", u32::from(c));
            }
            _ => out.push(c),
        }
    }
}

fn sheet_name(name: &str) -> String {
    let name = name.trim_matches(|c: char| c == '\'' || c.is_whitespace());
    let mut result = String::new();
    let mut units = 0;
    for c in name.chars() {
        units += c.len_utf16();
        if units > 31 {
            break;
        }
        result.push(
            if "[]:*?/\\".contains(c) || c.is_control() || forbidden(c) {
                '-'
            } else {
                c
            },
        );
    }
    let result = result.trim_end_matches(|c: char| c == '\'' || c.is_whitespace());
    if result.is_empty() || result.eq_ignore_ascii_case("History") {
        return "Table".into();
    }
    let mut escaped = String::new();
    escape(&mut escaped, result);
    escaped
}

fn column(mut number: usize) -> String {
    let mut letters = String::new();
    while number > 0 {
        number -= 1;
        letters.insert(0, char::from(b'A' + (number % 26) as u8));
        number /= 26;
    }
    letters
}

fn text(out: &mut String, value: &str) -> Result<(), String> {
    if value.encode_utf16().count() > 32767 || value.matches('\n').count() > 253 {
        return Err(
            "Excel accepts at most 32,767 characters and 253 line breaks per cell. Choose CSV."
                .into(),
        );
    }
    out.push_str(" t=\"inlineStr\"><is><t xml:space=\"preserve\">");
    escape(out, value);
    out.push_str("</t></is></c>");
    Ok(())
}

fn number_code(format: &NumberFormat, value: f64) -> String {
    let shown = match format.style {
        NumberStyle::Percent => value * 100.0,
        _ => value,
    };
    let shown = crate::formula::round15(shown);
    let mut code = String::from(if format.thousands { "#,##0" } else { "0" });
    let decimals = format
        .decimals
        .or_else(|| matches!(format.style, NumberStyle::Currency(_)).then_some(2));
    match decimals {
        None if shown.fract() == 0.0 => {}
        None if shown.abs() < 1e-15 => code = "0.##############E+00".into(),
        None => code.push_str(".###############"),
        Some(0) => {}
        Some(count) => {
            code.push('.');
            code.push_str(&"0".repeat(usize::from(count)));
        }
    }
    match &format.style {
        NumberStyle::Percent => code.push('%'),
        NumberStyle::Currency(currency) => {
            let _ = write!(code, " \"{currency}\"");
        }
        _ => {}
    }
    code
}

pub(crate) fn excel_days(serial: i64) -> f64 {
    (serial - i64::from((2..=60).contains(&serial))) as f64
}

fn date_value(day: &str) -> Option<(f64, &'static str)> {
    let serial = crate::typed_text::serial(day)?;
    if serial < 2 {
        return None;
    }
    let days = excel_days(serial);
    if day.len() == 10 {
        return Some((days, "yyyy-mm-dd"));
    }
    let hours = day.get(11..13)?.parse::<f64>().ok()?;
    let minutes = day.get(14..16)?.parse::<f64>().ok()?;
    Some((days + (hours * 60.0 + minutes) / 1440.0, "yyyy-mm-dd hh:mm"))
}

impl Workbook {
    pub(crate) fn new(name: String) -> Self {
        Self {
            name: sheet_name(&name),
            sheet: Part::new(),
            columns: Vec::new(),
            formats: Vec::new(),
            line: String::new(),
        }
    }

    pub(crate) fn header(&mut self, columns: &[usize], names: &[String]) -> Result<(), String> {
        if columns.len() > 16384 {
            return Err("Excel accepts at most 16,384 fields. Choose CSV.".into());
        }
        self.sheet.push(parts::START)?;
        if !columns.is_empty() {
            self.sheet.push("<cols>")?;
        }
        for (i, at) in columns.iter().enumerate() {
            let n = i + 1;
            let width = (names[*at].chars().count() + 4).clamp(20, 50);
            self.sheet.push(&format!(
                r#"<col min="{n}" max="{n}" width="{width}" customWidth="1"/>"#
            ))?;
            self.columns.push(column(n));
        }
        if !columns.is_empty() {
            self.sheet.push("</cols>")?;
        }
        self.sheet.push("<sheetData><row r=\"1\">")?;
        for (letter, at) in self.columns.iter().zip(columns) {
            self.line.clear();
            let _ = write!(self.line, r#"<c r="{letter}1" s="1""#);
            text(&mut self.line, &names[*at])?;
            self.sheet.push(&self.line)?;
        }
        self.sheet.push("</row>")
    }

    pub(crate) fn row<'a>(
        &mut self,
        n: usize,
        row: &Row,
        fields: impl Iterator<Item = Option<&'a Field>>,
        source: Option<(usize, &str)>,
    ) -> Result<(), String> {
        self.line.clear();
        let _ = write!(self.line, r#"<row r="{n}">"#);
        for (at, (letter, field)) in self.columns.iter().zip(fields).enumerate() {
            if let Some((_, name)) = source.filter(|(index, _)| *index == at) {
                let _ = write!(self.line, r#"<c r="{letter}{n}""#);
                text(&mut self.line, name)?;
                continue;
            }
            let Some(field) = field else { continue };
            let start = self.line.len();
            let _ = write!(self.line, r#"<c r="{letter}{n}""#);
            let number = match row.cell(&field.id) {
                Some(Cell::Number(value)) => Some((*value, number_code(&field.format, *value))),
                Some(Cell::Date(value)) => {
                    date_value(value).map(|(number, code)| (number, code.to_owned()))
                }
                Some(Cell::Checkbox(value)) => {
                    boolean(&mut self.line, *value);
                    continue;
                }
                None => match row.computed(&field.id) {
                    Some(Value::Number(value)) => {
                        let value = crate::formula::round15(*value);
                        Some((value, number_code(&field.format, value)))
                    }
                    Some(Value::Bool(value)) => {
                        boolean(&mut self.line, *value);
                        continue;
                    }
                    _ => None,
                },
                _ => None,
            };
            if let Some((number, code)) = number {
                if number != 0.0
                    && !(f64::MIN_POSITIVE..=9.99999999999999e307).contains(&number.abs())
                {
                    return Err("A number is outside Excel's range. Choose CSV.".into());
                }
                let style = if let Some(at) = self.formats.iter().position(|old| *old == code) {
                    at + 3
                } else {
                    if self.formats.len() >= 200 {
                        return Err("Too many number formats for Excel. Choose CSV.".into());
                    }
                    self.formats.push(code);
                    self.formats.len() + 2
                };
                let _ = write!(self.line, r#" s="{style}"><v>{number}</v></c>"#);
            } else {
                let plain = crate::table_export::plain(field, row);
                if plain.is_empty() {
                    self.line.truncate(start);
                    continue;
                }
                if plain.starts_with(['=', '+', '-', '@']) {
                    self.line.push_str(" s=\"2\"");
                }
                text(&mut self.line, &plain)?;
            }
            if self.line.len() > 65536 {
                self.sheet.push(&self.line)?;
                self.line.clear();
            }
        }
        self.line.push_str("</row>");
        self.sheet.push(&self.line)
    }

    pub(crate) fn finish(mut self) -> Result<Vec<u8>, String> {
        self.sheet.push("</sheetData></worksheet>")?;
        archive::package(self.sheet, parts::files(&self.name, &self.formats))
    }
}

fn boolean(out: &mut String, value: bool) {
    let _ = write!(out, r#" t="b"><v>{}</v></c>"#, u8::from(value));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_preserve_text_or_refuse_the_workbook() {
        let mut out = String::new();
        text(&mut out, &format!("{}😀\u{1}", "a".repeat(32764))).unwrap();
        assert!(out.contains("😀_x0001_"));
        assert!(text(&mut out, &"😀".repeat(16384)).is_err());
        assert!(text(&mut out, &"\n".repeat(254)).is_err());
        assert_eq!(column(16384), "XFD");
        assert!(
            Workbook::new(String::new())
                .header(&vec![0; 16385], &[])
                .is_err()
        );
        assert_eq!(sheet_name(&"😀".repeat(16)), "😀".repeat(15));
        assert_eq!(sheet_name("History"), "Table");
        let format = NumberFormat::default();
        assert_eq!(number_code(&format, 5.0), "#,##0");
        assert_eq!(number_code(&format, 5.5), "#,##0.###############");
    }
}
