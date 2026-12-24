use super::cascade::Pass;
use super::computed::Computed;
use super::selector::Generated;
use super::shown::clamp_of;
use crate::AppError;
use serde_json::{Value as Json, json};

const FAMILIES: [&str; 9] = [
    "font",
    "margin",
    "padding",
    "border",
    "background",
    "text-decoration",
    "color",
    "letter-spacing",
    "word-spacing",
];
const NAMES: [&str; 7] = [
    "line-height",
    "text-transform",
    "text-shadow",
    "box-shadow",
    "vertical-align",
    "float",
    "opacity",
];

pub fn takes(name: &str) -> bool {
    name.starts_with("--")
        || NAMES.contains(&name)
        || FAMILIES.iter().any(|family| name.starts_with(family))
}

fn opens(letter: char) -> bool {
    matches!(
        letter,
        '-' | '(' | '[' | '{' | '\u{2010}'
            ..='\u{2015}'
                | '\u{201a}'
                | '\u{201e}'
                | '\u{2045}'
                | '\u{3008}'
                | '\u{300a}'
                | '\u{300c}'
                | '\u{300e}'
                | '\u{3010}'
                | '\u{3014}'
                | '\u{3016}'
                | '\u{3018}'
                | '\u{301a}'
                | '\u{301c}'
                | '\u{301d}'
    )
}

fn is_mark(letter: char) -> bool {
    match letter {
        '_' | '$' | '+' | '<' | '=' | '>' | '^' | '`' | '|' | '~' => false,
        _ if letter.is_ascii() => letter.is_ascii_punctuation(),
        '\u{a1}' | '\u{a7}' | '\u{ab}' | '\u{b6}' | '\u{b7}' | '\u{bb}' | '\u{bf}' => true,
        '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{2043}' | '\u{2045}'..='\u{205e}' => true,
        '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{3011}' | '\u{3014}'..='\u{301f}' => true,
        _ => false,
    }
}

fn joins(letter: char) -> bool {
    matches!(letter, '\u{300}'..='\u{36f}' | '\u{fe00}'..='\u{fe0f}' | '\u{200d}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{20d0}'..='\u{20ff}')
}

fn cut(text: &str) -> Option<(usize, usize)> {
    let start = text.len() - text.trim_start().len();
    let mut letters = text[start..].char_indices().peekable();
    while letters
        .next_if(|(_, letter)| is_mark(*letter) || letter.is_whitespace())
        .is_some()
    {}
    let mut last = letters.next()?.1;
    while let Some((_, letter)) = letters.next_if(|(_, next)| joins(*next) || last == '\u{200d}') {
        last = letter;
    }
    while letters
        .next_if(|(_, letter)| is_mark(*letter) && !opens(*letter))
        .is_some()
    {}
    let end = letters.peek().map_or(text.len(), |(at, _)| start + at);
    Some((start, end))
}

pub fn out_of_flow(computed: &Computed) -> bool {
    let word = |name: &str| computed.values.get(name).and_then(Json::as_str);
    matches!(word("position"), Some("absolute" | "fixed"))
        || word("float").is_some_and(|side| side != "none")
        || word("display") == Some("none")
}

pub struct Stand {
    pub flows: bool,
    pub holds: bool,
    pub inline: bool,
    pub replaced: bool,
}

impl Stand {
    pub fn of(tag: &str, computed: &Computed) -> Self {
        let display = computed.values.get("display").and_then(Json::as_str);
        let flows = matches!(display, Some("block" | "list-item" | "flow-root"))
            || display == Some("-webkit-box") && clamp_of(&computed.values).is_some();
        Self {
            flows,
            holds: flows
                || matches!(
                    display,
                    Some("inline-block" | "table-cell" | "table-caption")
                ),
            inline: matches!(display, None | Some("inline" | "contents")),
            replaced: matches!(
                tag,
                "img" | "svg" | "canvas" | "input" | "select" | "textarea" | "br"
            ),
        }
    }
}

impl Pass<'_, '_> {
    pub fn heads(&mut self, index: usize, computed: &Computed) -> Option<Option<usize>> {
        let tag = self.elements.nodes[index].tag;
        let Stand {
            flows,
            holds,
            inline,
            replaced,
        } = Stand::of(tag, computed);
        let own = holds && !self.matched(index, Some(Generated::FirstLetter)).is_empty();
        let own = own.then_some(index);
        let apart = out_of_flow(computed);
        let before = self.letter;
        if apart || replaced || !flows && !inline {
            self.letter = own;
            return Some(before.filter(|_| apart));
        }
        self.letter = own.or(before);
        own.map(|_| None)
    }

    pub fn lettered(&mut self, text: &Json, parent: &Computed) -> Result<Vec<Json>, AppError> {
        let words = match text {
            Json::String(words) => words.clone(),
            Json::Number(number) => number.to_string(),
            _ => return Ok(vec![text.clone()]),
        };
        if words.trim().is_empty() {
            return Ok(vec![text.clone()]);
        }
        let Some(owner) = self.letter.take() else {
            return Ok(vec![text.clone()]);
        };
        let Some((start, end)) = cut(&words) else {
            return Ok(vec![text.clone()]);
        };
        let computed = self.styled(owner, Some(Generated::FirstLetter), parent)?;
        let letter = json!({"type": "::first-letter", "s": computed.id, "props": {}, "children": [&words[start..end]]});
        let around = [
            json!(words[..start].to_owned()),
            letter,
            json!(words[end..].to_owned()),
        ];
        Ok(around.into_iter().filter(|part| *part != "").collect())
    }
}

#[cfg(test)]
mod tests {
    use super::cut;

    #[test]
    fn a_first_letter_takes_the_marks_around_it() {
        for (text, letter) in [
            ("Once", Some("O")),
            ("  “It’s", Some("“I")),
            ("(a) b", Some("(a)")),
            ("- a dash", Some("- a")),
            ("e\u{301}t", Some("e\u{301}")),
            ("👩\u{200d}🚀 up", Some("👩\u{200d}🚀")),
            ("a-b", Some("a")),
            ("a.b", Some("a.")),
            ("...", None),
        ] {
            let cut = cut(text).map(|(start, end)| &text[start..end]);
            assert_eq!(cut, letter, "{text}");
        }
    }
}
