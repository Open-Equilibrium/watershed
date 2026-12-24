use std::collections::BTreeMap;

use visible_text::hides_in_name;

use crate::automation::field_text;
use crate::markdown;
use crate::store::Store;
use crate::workspace_markdown::LeftOut;
use crate::{BlockId, BlockKind, Error, FieldKind, Permission, RowId, Workspace};

pub(crate) const MAX_VALUE: usize = 4_000;
const NOTES: usize = 600;
const UNREACHABLE: &str = ", and this thread cannot read the rest.";
const SHORTENED: &str = " … (shortened)";

fn escaped(letter: char) -> String {
    match letter {
        '\n' => "\\n".into(),
        '"' => "\\\"".into(),
        '\\' => "\\\\".into(),
        letter if hides_in_name(letter) => {
            let mut units = [0; 2];
            let units = letter.encode_utf16(&mut units).iter();
            units.map(|unit| format!("\\u{unit:04x}")).collect()
        }
        letter => letter.into(),
    }
}

pub(crate) fn quoted(text: &str) -> String {
    let end = text.char_indices().nth(MAX_VALUE).map(|(at, _)| at);
    let mut out = String::from("\"");
    out.extend(text[..end.unwrap_or(text.len())].chars().map(escaped));
    if end.is_some() {
        out.push_str(SHORTENED);
    }
    out.push('"');
    out
}

pub(crate) fn quoted_within(text: &str, most: usize) -> (String, bool) {
    let (mut out, mut length) = (String::from("\""), 2);
    let mut fitting = out.len();
    for letter in text.chars().map(escaped) {
        length += letter.chars().count();
        if length > most {
            out.truncate(fitting);
            out.push_str(SHORTENED);
            out.push('"');
            return (out, true);
        }
        out.push_str(&letter);
        if length + SHORTENED.chars().count() <= most {
            fitting = out.len();
        }
    }
    out.push('"');
    (out, false)
}

fn left_out_note(left_out: &[LeftOut]) -> Option<String> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for left in left_out {
        let name = match left.kind {
            BlockKind::Database => "Table out of reach of this Automation's Role",
            BlockKind::Media => "file",
            BlockKind::Whiteboard => "whiteboard",
            BlockKind::Calculation => "calculation",
            BlockKind::Chart => "Chart",
            BlockKind::App => "App",
            BlockKind::Conversation => "conversation",
            _ => "other Block",
        };
        *counts.entry(name).or_default() += 1;
    }
    let told = |(name, count): (&str, usize)| format!("{name} ({count})");
    let told: Vec<String> = counts.into_iter().map(told).collect();
    (!told.is_empty()).then(|| format!("(Left out of the Page: {}.)\n", told.join(", ")))
}

impl<S: Store> Workspace<S> {
    pub(crate) fn row_data(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        row: &RowId,
        most: usize,
        liq: Option<&str>,
    ) -> Result<String, Error> {
        let most = most.saturating_sub(NOTES + liq.map_or(0, |liq| liq.chars().count()));
        let mut text = format!("Row: {row}\n");
        let mut length = text.chars().count();
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let hidden = self.hidden_fields(reader, table, &database, &[])?;
        let shown = self.shown_row(reader, table, row)?;
        for field in &database.fields {
            if matches!(field.kind, FieldKind::Button | FieldKind::Agent) {
                continue;
            }
            let value = if hidden.contains(&field.id) {
                "(hidden from this Automation's Role)".to_owned()
            } else {
                quoted(&field_text(field, &shown))
            };
            let line = format!("{}: {value}\n", quoted(&field.name));
            let longer = length + line.chars().count();
            if longer > most {
                let more = liq.map_or(UNREACHABLE, |_| "; read them in the Table.");
                text.push_str(&format!("(More fields do not fit{more})\n"));
                length = most;
                break;
            }
            text.push_str(&line);
            length = longer;
        }
        text.push_str(&self.row_page_data(
            reader,
            (table, row),
            most.saturating_sub(length),
            liq,
        )?);
        Ok(text)
    }

    fn row_page_data(
        &mut self,
        reader: &Permission,
        (table, row): (&BlockId, &RowId),
        room: usize,
        liq: Option<&str>,
    ) -> Result<String, Error> {
        let mut left_out = Vec::new();
        let items = self.scanning(|w| {
            let page = w.row_page(table, row)?;
            match w.holds_content(&page)? {
                true => w.reachable_items(&page, reader, room, &mut left_out),
                false => Ok(Vec::new()),
            }
        })?;
        let said = markdown::write(None, &items, &str::to_owned);
        let said = said.trim();
        let mut text = String::new();
        if !said.is_empty() {
            let around = "Page: \n".len();
            let least = around + SHORTENED.chars().count() + 2;
            let mut whole = false;
            if room > least {
                let (value, shortened) = quoted_within(said, room - around);
                text = format!("Page: {value}\n");
                whole = !shortened;
            }
            if !whole {
                let more = liq.map_or(UNREACHABLE.to_owned(), |liq| {
                    format!(". Read it with: \"{liq}\" page read {row}")
                });
                text.push_str(&format!("(Not all of the Page fits{more})\n"));
            }
        }
        text.extend(left_out_note(&left_out));
        Ok(text)
    }
}
