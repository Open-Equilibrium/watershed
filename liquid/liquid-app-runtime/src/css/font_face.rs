use super::assets;
use super::faces::LEAN;
use super::installed;
use super::open::Terms;
use super::sheet::Parser;
use super::tokens::{Failure, Token, failure, print, split, trimmed, words};
use super::value::{Context, Quantity, evaluate};
use crate::MAX_CSS_LIST;
use serde_json::{Value as Json, json};

pub const NORMAL_WEIGHT: f64 = 400.0;
const FORMATS: &[&str] = &[
    "truetype",
    "opentype",
    "woff",
    "woff2",
    "truetype-variations",
    "opentype-variations",
    "woff-variations",
    "woff2-variations",
];
const STRETCHES: &[(&str, f64)] = &[
    ("ultra-condensed", 50.0),
    ("extra-condensed", 62.5),
    ("condensed", 75.0),
    ("semi-condensed", 87.5),
    ("normal", 100.0),
    ("semi-expanded", 112.5),
    ("expanded", 125.0),
    ("extra-expanded", 150.0),
    ("ultra-expanded", 200.0),
];

type Outcome<T> = Result<T, String>;

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    File(String),
    Local(&'static str, u32, bool),
}

#[derive(Clone, Debug)]
pub struct Descriptors {
    pub family: String,
    pub sources: Vec<Source>,
    pub file: Option<String>,
    pub local: Option<(&'static str, u32, bool)>,
    pub weight: Option<[f64; 2]>,
    pub stretch: Option<[f64; 2]>,
    pub lean: Option<[f64; 2]>,
    pub ranges: Vec<[u32; 2]>,
    pub adjust: f64,
    pub ascent: Option<f64>,
    pub descent: Option<f64>,
    pub gap: Option<f64>,
    pub place: String,
    pub terms: Terms,
}

impl Descriptors {
    pub fn covers(&self, code: u32) -> bool {
        let within = |range: &[u32; 2]| (range[0]..=range[1]).contains(&code);
        self.ranges.is_empty() || self.ranges.iter().any(within)
    }

    pub fn json(&self) -> Json {
        json!({
            "family": self.family, "file": self.file, "local": self.local,
            "ranges": self.ranges, "adjust": self.adjust, "ascent": self.ascent,
            "descent": self.descent, "gap": self.gap, "place": self.place,
        })
    }
}

pub fn stretch(value: &[Token], context: &Context) -> Outcome<f64> {
    if let [Token::Ident(word)] = value {
        let known = STRETCHES.iter().find(|(name, _)| name == word);
        return known
            .map(|(_, share)| *share)
            .ok_or_else(|| "use a percentage, condensed, normal or expanded".into());
    }
    match evaluate(value, context)? {
        Quantity::Percent(share) if share >= 0.0 => Ok(share),
        _ => Err("use a percentage from 50% to 200%".into()),
    }
}

pub fn lean(value: &[Token], context: &Context) -> Outcome<f64> {
    match value {
        [Token::Ident(word)] if word == "normal" => Ok(0.0),
        [Token::Ident(word)] if word == "italic" || word == "oblique" => Ok(LEAN),
        [Token::Ident(word), angle @ ..] if word == "oblique" => {
            match evaluate(trimmed(angle), context)? {
                Quantity::Angle(degrees) if degrees.abs() <= 90.0 => Ok(degrees),
                _ => Err("oblique takes an angle from -90deg to 90deg".into()),
            }
        }
        _ => Err("use normal, italic or oblique".into()),
    }
}

fn weight(token: &Token) -> Outcome<f64> {
    match token {
        Token::Ident(word) if word == "normal" => Ok(NORMAL_WEIGHT),
        Token::Ident(word) if word == "bold" => Ok(700.0),
        Token::Number(weight) if (1.0..=1000.0).contains(weight) => Ok(*weight),
        _ => Err("use a weight from 1 to 1000, normal or bold, or two of them".into()),
    }
}

fn range(value: &[Token], read: impl Fn(&Token) -> Outcome<f64>) -> Outcome<[f64; 2]> {
    let (first, second) = match words(value).as_slice() {
        [one] => (read(one)?, read(one)?),
        [first, second] => (read(first)?, read(second)?),
        _ => return Err("it takes one or two values".into()),
    };
    Ok([first.min(second), first.max(second)])
}

fn leans(value: &[Token], context: &Context) -> Outcome<[f64; 2]> {
    match words(value).as_slice() {
        [Token::Ident(word), angles @ ..] if word == "oblique" && !angles.is_empty() => {
            let angles: Vec<_> = angles.iter().map(|angle| (*angle).clone()).collect();
            range(&angles, |angle| {
                lean(&[Token::Ident("oblique".into()), angle.clone()], context)
            })
        }
        _ => lean(value, context).map(|lean| [lean, lean]),
    }
}

fn declared(
    value: &[Token],
    read: impl Fn(&[Token]) -> Outcome<[f64; 2]>,
) -> Outcome<Option<[f64; 2]>> {
    match value {
        [Token::Ident(word)] if word == "auto" => Ok(None),
        value => read(value).map(Some),
    }
}

fn percentage(value: &[Token], context: &Context) -> Outcome<Option<f64>> {
    match value {
        [Token::Ident(word)] if word == "normal" => Ok(None),
        value => match evaluate(value, context)? {
            Quantity::Percent(share) if (0.0..=1000.0).contains(&share) => Ok(Some(share / 100.0)),
            _ => Err("use a percentage from 0% to 1000%, or normal".into()),
        },
    }
}

fn unicode(text: &str) -> Outcome<Vec<[u32; 2]>> {
    let bad = || "write ranges such as U+0025-00FF, U+4??".to_owned();
    let read = |part: &str| {
        let part = part.trim().to_ascii_uppercase();
        let part = part.strip_prefix("U+").ok_or_else(bad)?;
        let (low, high) = match part.split_once('-') {
            Some((low, high)) => (low.to_owned(), high.to_owned()),
            None => (part.replace('?', "0"), part.replace('?', "F")),
        };
        let code = |text: &str| u32::from_str_radix(text.trim(), 16).map_err(|_| bad());
        let (low, high) = (code(&low)?, code(&high)?);
        match low <= high && high <= u32::from(char::MAX) {
            true => Ok([low, high]),
            false => Err(bad()),
        }
    };
    let found: Vec<_> = text.split(',').map(read).collect::<Outcome<_>>()?;
    match found.len() > MAX_CSS_LIST {
        true => Err(format!("it has more than {MAX_CSS_LIST} ranges")),
        false => Ok(found),
    }
}

fn source(value: &[Token], folder: &str) -> Outcome<Option<Source>> {
    let words = words(value);
    let format = words.iter().find_map(|token| match token {
        Token::Function(name, args) if name == "format" => Some(print(args).replace('"', "")),
        _ => None,
    });
    match words.first() {
        Some(Token::Function(name, args)) if name == "local" => {
            let name = print(args).replace('"', "");
            let found = installed::local(&name);
            Ok(found.map(|(family, weight, italic)| Source::Local(family, weight, italic)))
        }
        Some(Token::Url(url)) => {
            let known = |format: &String| FORMATS.contains(&format.to_ascii_lowercase().as_str());
            let readable = format.as_ref().map_or(crate::asset::is_font(url), known);
            if url.contains("//") {
                return assets::locate(url, folder).map(|path| Some(Source::File(path)));
            }
            match readable {
                true => Ok(Some(Source::File(assets::locate(url, folder)?))),
                false => Ok(None),
            }
        }
        _ => Err("src needs url(\"./font.ttf\") or local(\"Arial\")".into()),
    }
}

impl Parser<'_> {
    pub(super) fn font_face(&mut self, start: usize, terms: &Terms) -> Result<(), Failure> {
        let context = Context::default();
        let mut made = Descriptors {
            family: String::new(),
            sources: Vec::new(),
            file: None,
            local: None,
            weight: None,
            stretch: None,
            lean: None,
            ranges: Vec::new(),
            adjust: 1.0,
            ascent: None,
            descent: None,
            gap: None,
            place: self.place(start),
            terms: terms.clone(),
        };
        let mut sourced = false;
        loop {
            self.scanner.skip_space()?;
            while self.scanner.eat(';') {
                self.scanner.skip_space()?;
            }
            if self.scanner.eat('}') {
                break;
            }
            let at = self.scanner.at;
            let head = print(&self.scanner.until(&[':', '}'])?).to_ascii_lowercase();
            if !self.scanner.eat(':') {
                return failure(at, "@font-face is not closed");
            }
            let from = self.scanner.at;
            if head == "unicode-range" {
                let text = self.scanner.rest();
                let text = &text[..text.find([';', '}']).unwrap_or(text.len())];
                self.scanner.at += text.len();
                made.ranges = unicode(text).or_else(|message| {
                    failure(from, format!("unicode-range: {} {message}", text.trim()))
                })?;
                continue;
            }
            let value = self.scanner.until(&[';', '}'])?;
            let value = trimmed(&value);
            let mut read = || -> Outcome<()> {
                match head.as_str() {
                    "font-family" => {
                        made.family = match value {
                            [Token::Text(name)] => name.clone(),
                            value => print(value),
                        }
                    }
                    "src" => {
                        sourced = true;
                        let parts = split(value, &Token::Comma);
                        if parts.len() > MAX_CSS_LIST {
                            return Err(format!("src has more than {MAX_CSS_LIST} entries"));
                        }
                        let parts = parts.into_iter().map(|part| source(part, &self.folder));
                        let found: Vec<_> = parts.collect::<Outcome<_>>()?;
                        made.sources = found.into_iter().flatten().collect();
                        made.place = self.place(at);
                    }
                    "font-weight" => made.weight = declared(value, |value| range(value, weight))?,
                    "font-stretch" | "font-width" => {
                        made.stretch = declared(value, |value| {
                            range(value, |token| {
                                stretch(std::slice::from_ref(token), &context)
                            })
                        })?;
                    }
                    "font-style" => made.lean = declared(value, |value| leans(value, &context))?,
                    "size-adjust" => made.adjust = percentage(value, &context)?.unwrap_or(1.0),
                    "ascent-override" => made.ascent = percentage(value, &context)?,
                    "descent-override" => made.descent = percentage(value, &context)?,
                    "line-gap-override" => made.gap = percentage(value, &context)?,
                    "font-display"
                    | "font-feature-settings"
                    | "font-variation-settings"
                    | "font-named-instance"
                    | "font-language-override" => {}
                    other => return Err(format!("{other} is not a part of @font-face")),
                }
                Ok(())
            };
            read().or_else(|message| failure(at, format!("{head}: {message}")))?;
        }
        if made.family.is_empty() || !sourced {
            return failure(start, "@font-face needs font-family and src");
        }
        self.sheet.defined.fonts.push(made);
        Ok(())
    }
}
