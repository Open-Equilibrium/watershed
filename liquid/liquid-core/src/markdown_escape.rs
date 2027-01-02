use std::ops::Range;

use pulldown_cmark::{Event, Parser};

use crate::markdown::options;

fn math_read(text: &str) -> Vec<Range<usize>> {
    let line = format!("a{text}");
    let events = Parser::new_ext(&line, options()).into_offset_iter();
    let math =
        events.filter(|(event, _)| matches!(event, Event::InlineMath(_) | Event::DisplayMath(_)));
    math.map(|(_, at)| at.start - 1..at.end - 1).collect()
}

fn math_in(text: &str, blank: bool) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        if line.matches('$').nth(1).is_some() {
            let plain = |ch: char| match ch {
                '$' | '\\' | '{' | '}' | ' ' | '\t' => ch.to_string(),
                _ => "a".repeat(ch.len_utf8()),
            };
            let plain: String = line.chars().map(plain).collect();
            let shown_alone = |at: &Range<usize>| {
                blank
                    && line[at.clone()].starts_with("$$")
                    && text[..start + at.start].trim().is_empty()
            };
            let math = math_read(&plain).into_iter();
            let math = math.filter(|at| !shown_alone(at));
            found.extend(math.map(|at| start + at.start..start + at.end));
        }
        start += line.len() + 1;
    }
    found
}

fn spells_entity(text: &str) -> bool {
    let name = text.strip_prefix('&').unwrap_or_default();
    let name = name.strip_prefix('#').unwrap_or(name);
    let end = name.find(|ch: char| !ch.is_ascii_alphanumeric());
    end.is_some_and(|end| end > 0 && name[end..].starts_with(';'))
}

pub(crate) fn destination(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for (at, ch) in url.char_indices() {
        if matches!(ch, '\\' | '<' | '>') || ch == '&' && spells_entity(&url[at..]) {
            out.push('\\');
        }
        out.push(ch);
    }
    if url.contains(['(', ')', ' ', '\t']) {
        format!("<{out}>")
    } else {
        out
    }
}

pub(crate) fn literal(text: &str) -> String {
    escaped(text, false, false, &[]).0
}

pub(crate) fn escape(text: &str, line_start: bool, blank: bool, more_dollars: bool) -> String {
    let math = math_in(text, blank);
    let (out, written) = escaped(text, line_start, more_dollars, &math);
    if math.is_empty() || math_read(&out) == written {
        return out;
    }
    escaped(text, line_start, more_dollars, &[]).0
}

fn escaped(
    text: &str,
    line_start: bool,
    more_dollars: bool,
    math: &[Range<usize>],
) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(text.len());
    let mut written = Vec::new();
    let mut math = math.iter().peekable();
    let chars: Vec<char> = text.chars().collect();
    let closes = |pair: &[char]| pair[1] == '$' && !pair[0].is_ascii_whitespace();
    let last = chars.windows(2).rposition(closes);
    let (mut first, mut number) = (line_start, false);
    let mut at = 0;
    for (index, &ch) in chars.iter().enumerate() {
        let here = at;
        at += ch.len_utf8();
        while math.next_if(|math| math.end <= here).is_some() {}
        if let Some(math) = math.peek().filter(|math| math.start <= here) {
            if math.start == here {
                written.push(out.len()..out.len() + math.len());
            }
            out.push(ch);
            (first, number) = (false, false);
            continue;
        }
        let before = index.checked_sub(1).map(|at| chars[at]);
        let after = chars.get(index + 1).copied();
        let free = |side: Option<char>| side.is_none_or(char::is_whitespace);
        let word = |side: Option<char>| side.is_some_and(char::is_alphanumeric);
        let emphasis = match ch {
            '*' | '~' => !(free(before) && free(after)),
            '_' => !(free(before) && free(after)) && !(word(before) && word(after)),
            _ => false,
        };
        let opens = ch == '$'
            && !after.is_some_and(|after| after != '\n' && after.is_ascii_whitespace())
            && (more_dollars || last.is_some_and(|last| last >= index));
        if emphasis
            || opens
            || ch == '&' && spells_entity(&text[here..])
            || matches!(ch, '\\' | '`' | '[' | ']' | '<')
            || (first && matches!(ch, '#' | '>' | '-' | '+' | '=' | '|' | '*' | '_'))
            || (number && matches!(ch, '.' | ')'))
        {
            out.push('\\');
        }
        number = (first || number) && ch.is_ascii_digit();
        first = ch == '\n' || first && ch == ' ';
        out.push(ch);
    }
    (out, written)
}
