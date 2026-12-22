pub fn visible(text: &str) -> String {
    written_out(text, hides)
}

pub fn visible_name(name: &str) -> String {
    written_out(name, hides_in_name)
}

pub fn visible_lines(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        match line.strip_suffix("\r\n") {
            Some(body) => {
                push_written_out(&mut shown, body, hides);
                shown.push_str("\r\n");
            }
            None => push_written_out(&mut shown, line, hides),
        }
    }
    shown
}

pub fn from_visible(shown: &str) -> String {
    let mut text = String::with_capacity(shown.len());
    let mut rest = shown;
    while let Some(at) = rest.find("<U+") {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        let written = rest.as_bytes()[3..]
            .iter()
            .take(7)
            .position(|&b| b == b'>')
            .filter(|end| (4..=6).contains(end))
            .and_then(|end| {
                let digits = &rest[3..3 + end];
                let canonical = (end == 4 || !digits.starts_with('0'))
                    && digits
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'));
                let character = u32::from_str_radix(digits, 16)
                    .ok()
                    .and_then(char::from_u32)?;
                (canonical && (character == '<' || hides_in_name(character)))
                    .then_some((character, 4 + end))
            });
        match written {
            Some((character, length)) => {
                text.push(character);
                rest = &rest[length..];
            }
            None => {
                text.push('<');
                rest = &rest[1..];
            }
        }
    }
    text.push_str(rest);
    text
}

fn written_out(text: &str, marked: impl Fn(char) -> bool) -> String {
    let mut shown = String::with_capacity(text.len());
    push_written_out(&mut shown, text, marked);
    shown
}

fn push_written_out(shown: &mut String, text: &str, marked: impl Fn(char) -> bool) {
    for (at, character) in text.char_indices() {
        let marker = character == '<' && text[at + 1..].starts_with("U+");
        if marked(character) || marker {
            use std::fmt::Write;
            let _ = write!(shown, "<U+{:04X}>", u32::from(character));
        } else {
            shown.push(character);
        }
    }
}

pub(crate) fn hides_in_name(character: char) -> bool {
    character == '\n' || character == '\t' || hides(character)
}

pub fn hides(character: char) -> bool {
    (character.is_control() && character != '\n' && character != '\t')
        || matches!(
            u32::from(character),
            0xAD | 0x34F
                | 0x600..=0x605
                | 0x61C
                | 0x6DD
                | 0x70F
                | 0x890..=0x891
                | 0x8E2
                | 0x115F..=0x1160
                | 0x17B4..=0x17B5
                | 0x180B..=0x180F
                | 0x200B..=0x200F
                | 0x2028..=0x202E
                | 0x2060..=0x206F
                | 0x3164
                | 0xFE00..=0xFE0F
                | 0xFEFF
                | 0xFFA0
                | 0xFFF0..=0xFFFB
                | 0x110BD
                | 0x110CD
                | 0x13430..=0x1343F
                | 0x1BCA0..=0x1BCA3
                | 0x1D173..=0x1D17A
                | 0xE0000..=0xE0FFF
        )
}
