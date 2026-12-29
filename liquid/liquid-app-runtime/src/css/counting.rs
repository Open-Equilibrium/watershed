use super::property::styles;
use crate::{MAX_CSS_LIST, MAX_WORKER_RESPONSE_BYTES};
use serde_json::Value as Json;
use std::collections::BTreeMap;

const MOST: f64 = 2_147_483_647.0;
const GREEK: &str = "αβγδεζηθικλμνξοπρστυφχψω";
const LATIN: &str = "abcdefghijklmnopqrstuvwxyz";
const ROMAN: [(i64, &str); 13] = [
    (1000, "m"),
    (900, "cm"),
    (500, "d"),
    (400, "cd"),
    (100, "c"),
    (90, "xc"),
    (50, "l"),
    (40, "xl"),
    (10, "x"),
    (9, "ix"),
    (5, "v"),
    (4, "iv"),
    (1, "i"),
];

const DIGITS: [(&str, u32); 19] = [
    ("arabic-indic", 0x660),
    ("bengali", 0x9e6),
    ("cambodian", 0x17e0),
    ("devanagari", 0x966),
    ("gujarati", 0xae6),
    ("gurmukhi", 0xa66),
    ("kannada", 0xce6),
    ("khmer", 0x17e0),
    ("lao", 0xed0),
    ("malayalam", 0xd66),
    ("mongolian", 0x1810),
    ("myanmar", 0x1040),
    ("oriya", 0xb66),
    ("persian", 0x6f0),
    ("tamil", 0xbe6),
    ("telugu", 0xc66),
    ("thai", 0xe50),
    ("tibetan", 0xf20),
    ("urdu", 0x6f0),
];

type Values = BTreeMap<&'static str, Json>;

#[derive(Debug, Default)]
pub struct Counting {
    scopes: Vec<Vec<(String, f64)>>,
    quotes: usize,
    pub hidden: usize,
}

fn pairs(values: &Values, name: &str) -> Vec<(String, f64)> {
    let list = values.get(name).and_then(Json::as_array);
    let pair = |entry: &Json| Some((entry[0].as_str()?.to_owned(), entry[1].as_f64()?));
    list.into_iter().flatten().filter_map(pair).collect()
}

impl Counting {
    pub fn enter(&mut self) {
        self.scopes.push(Vec::new());
    }

    pub fn leave(&mut self) {
        self.scopes.pop();
    }

    fn start(&mut self, name: String, amount: f64) {
        if self.scopes.is_empty() {
            self.enter();
        }
        let Some(scope) = self.scopes.last_mut() else {
            return;
        };
        match scope.iter().position(|(known, _)| *known == name) {
            Some(at) => scope[at].1 = amount,
            None if scope.len() < MAX_CSS_LIST => scope.push((name, amount)),
            None => {}
        }
    }

    fn change(&mut self, name: String, change: impl Fn(f64) -> f64) {
        let mut scopes = self.scopes.iter_mut().rev();
        let held = scopes.find_map(|scope| scope.iter_mut().find(|(known, _)| *known == name));
        match held {
            Some(held) => held.1 = change(held.1).clamp(-MOST, MOST),
            None => self.start(name, change(0.0).clamp(-MOST, MOST)),
        }
    }

    pub fn count(&mut self, values: &Values, list: Option<f64>, item: Option<(f64, Option<f64>)>) {
        if self.hidden > 0 {
            return;
        }
        if let Some(first) = list {
            self.start("list-item".into(), first);
        }
        for (name, amount) in pairs(values, "counter-reset") {
            self.start(name, amount.clamp(-MOST, MOST));
        }
        let steps = pairs(values, "counter-increment");
        if let Some((step, value)) = item {
            let named = steps.iter().any(|(name, _)| name == "list-item");
            if !named {
                self.change("list-item".into(), |held| value.unwrap_or(held + step));
            }
        }
        for (name, amount) in steps {
            self.change(name, |held| held + amount);
        }
        for (name, amount) in pairs(values, "counter-set") {
            self.change(name, |_| amount);
        }
    }

    pub fn words(
        &mut self,
        values: &Values,
        spoken: &impl Fn() -> Option<String>,
    ) -> Option<String> {
        let parts = values.get("content").and_then(Json::as_array)?;
        let mut text = String::new();
        for part in parts {
            if text.len() > MAX_WORKER_RESPONSE_BYTES {
                break;
            }
            if let Some(words) = part.as_str() {
                text += words;
            } else if let Some(name) = part["count"].as_str() {
                let style = part["style"].as_str().unwrap_or("decimal");
                let scopes = self.scopes.iter().flatten();
                let held = scopes.filter(|(known, _)| known == name);
                let mut held: Vec<f64> = held.map(|(_, amount)| *amount).collect();
                if held.is_empty() {
                    held.push(0.0);
                }
                match part["between"].as_str() {
                    None => text += &counted(style, held[held.len() - 1]),
                    Some(between) => {
                        let all = held.into_iter().map(|amount| counted(style, amount));
                        text += &all.collect::<Vec<_>>().join(between);
                    }
                }
            } else if let Some(quote) = part["quote"].as_str() {
                text += &self.quote(quote, values.get("quotes"), spoken);
            }
        }
        Some(text)
    }

    fn quote(
        &mut self,
        quote: &str,
        marks: Option<&Json>,
        spoken: &impl Fn() -> Option<String>,
    ) -> String {
        let usual;
        let marks: Vec<&str> = match marks.and_then(Json::as_array) {
            Some(marks) => marks.iter().filter_map(Json::as_str).collect(),
            None => {
                usual = quotes_in(&spoken().unwrap_or_default()).map(String::from);
                usual.iter().map(String::as_str).collect()
            }
        };
        let opens = quote.ends_with("open-quote");
        if !opens {
            if self.quotes == 0 {
                return String::new();
            }
            self.quotes -= 1;
        }
        let pair = self.quotes.min((marks.len() / 2).max(1) - 1);
        self.quotes += usize::from(opens);
        match quote.starts_with("no-") {
            true => String::new(),
            false => {
                let mark = marks.get(pair * 2 + usize::from(!opens));
                mark.copied().unwrap_or_default().to_owned()
            }
        }
    }
}

fn quotes_in(language: &str) -> [char; 4] {
    let language = language.to_ascii_lowercase();
    let marks = match language.as_str() {
        "fr-ch" | "az-cyrl" => "«»‹›",
        "fr-ca" => "«»”“",
        "bs-cyrl" => "„“‚‘",
        "zh-hant" => "「」『』",
        _ => match language.split('-').next().unwrap_or_default() {
            "am" | "fa" => "«»‹›",
            "ar" | "ur" => "”“’‘",
            "bg" | "lt" => "„“„“",
            "ca" | "el" | "it" | "pt" if language != "pt" && language != "pt-br" => "«»“”",
            "cs" | "de" | "et" | "hr" | "sk" | "sl" => "„“‚‘",
            "fi" | "he" | "sv" => "””’’",
            "fr" => "«»«»",
            "hu" => "„”»«",
            "ja" => "「」『』",
            "nb" | "nn" | "no" => "«»‘’",
            "nl" => "‘’‘’",
            "pl" | "ro" => "„”«»",
            "ru" | "uk" => "«»„“",
            "sr" => "„”’’",
            _ => "“”‘’",
        },
    };
    let mut marks = marks.chars();
    std::array::from_fn(|_| marks.next().unwrap_or_default())
}

fn lettered(number: i64, letters: &str) -> String {
    let letters: Vec<char> = letters.chars().collect();
    let count = letters.len() as i64;
    let (mut rest, mut text) = (number, Vec::new());
    while rest > 0 {
        text.push(letters[((rest - 1) % count) as usize]);
        rest = (rest - 1) / count;
    }
    text.iter().rev().collect()
}

fn roman(number: i64) -> String {
    let (mut rest, mut text) = (number, String::new());
    for (value, letters) in ROMAN {
        while rest >= value {
            text += letters;
            rest -= value;
        }
    }
    text
}

fn counted(style: &str, amount: f64) -> String {
    debug_assert!(styles().split(' ').any(|known| known == style));
    let number = amount as i64;
    let small = (1..4000).contains(&number);
    match style {
        "none" => String::new(),
        "disc" => "•".into(),
        "circle" => "◦".into(),
        "square" => "▪".into(),
        "disclosure-open" => "▾".into(),
        "disclosure-closed" => "▸".into(),
        "decimal-leading-zero" if number < 0 => format!("-{:02}", -number),
        "decimal-leading-zero" => format!("{number:02}"),
        "lower-alpha" | "lower-latin" if number > 0 => lettered(number, LATIN),
        "upper-alpha" | "upper-latin" if number > 0 => lettered(number, LATIN).to_ascii_uppercase(),
        "lower-greek" if number > 0 => lettered(number, GREEK),
        "lower-roman" if small => roman(number),
        "upper-roman" if small => roman(number).to_ascii_uppercase(),
        _ => {
            let usual = number.to_string();
            let digits = DIGITS.iter().find(|(known, _)| *known == style);
            digits.map_or(usual.clone(), |(_, zero)| {
                let turned = usual.chars().map(|sign| {
                    let digit = sign
                        .to_digit(10)
                        .and_then(|digit| char::from_u32(zero + digit));
                    digit.unwrap_or(sign)
                });
                turned.collect()
            })
        }
    }
}
