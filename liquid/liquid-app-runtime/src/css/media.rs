use super::condition::Condition;
use super::property::px;
use super::tokens::{Token, print, split, words};
use super::value::{Context, Quantity, evaluate};

pub type Media = Condition<Feature>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    pub dark: bool,
    pub reduced: bool,
    pub contrast: bool,
    pub inverted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Measure {
    Width,
    Height,
    Inline,
    Block,
    Ratio,
    Scale,
    Depth,
}

#[derive(Clone, Debug)]
pub enum Feature {
    Size(Measure, char, bool, f64),
    Dark(bool),
    Reduced(bool),
    Contrast(bool),
    Inverted(bool),
}

const DEPTH: f64 = 8.0;

impl Feature {
    pub fn turned(&self, vertical: bool) -> Self {
        match self {
            Self::Size(measure, how, equal, limit) => {
                let measure = match (measure, vertical) {
                    (Measure::Inline, false) | (Measure::Block, true) => Measure::Width,
                    (Measure::Block, false) | (Measure::Inline, true) => Measure::Height,
                    (measure, _) => *measure,
                };
                Self::Size(measure, *how, *equal, *limit)
            }
            other => other.clone(),
        }
    }

    pub fn holds(&self, screen: Screen) -> bool {
        match self {
            Self::Size(measure, how, equal, limit) => {
                let held = match measure {
                    Measure::Width | Measure::Inline => screen.width,
                    Measure::Height | Measure::Block => screen.height,
                    Measure::Ratio => screen.width / screen.height.max(1.0),
                    Measure::Scale => screen.scale,
                    Measure::Depth => DEPTH,
                };
                (*equal && (held - limit).abs() < 1e-6)
                    || (*how == '<' && held < *limit)
                    || (*how == '>' && held > *limit)
            }
            Self::Dark(dark) => screen.dark == *dark,
            Self::Reduced(reduced) => screen.reduced == *reduced,
            Self::Contrast(contrast) => screen.contrast == *contrast,
            Self::Inverted(inverted) => screen.inverted == *inverted,
        }
    }
}

pub fn holds(media: &Media, screen: Screen) -> bool {
    media.holds(&|feature| feature.holds(screen))
}

pub fn query(tokens: &[Token]) -> Result<Media, String> {
    let parts = split(tokens, &Token::Comma).into_iter().map(one);
    let mut parts = parts.collect::<Result<Vec<_>, _>>()?;
    Ok(match parts.len() {
        1 => parts.remove(0),
        _ => Condition::Any(parts),
    })
}

const TYPES: [&str; 11] = [
    "all",
    "screen",
    "print",
    "tty",
    "tv",
    "projection",
    "handheld",
    "braille",
    "embossed",
    "aural",
    "speech",
];

fn one(part: &[Token]) -> Result<Media, String> {
    let all = words(part);
    let named = |word: Option<&&Token>, name: &str| matches!(word, Some(Token::Ident(word)) if word.eq_ignore_ascii_case(name));
    let prefix = usize::from(named(all.first(), "not") || named(all.first(), "only"));
    let kind = match all.get(prefix) {
        Some(Token::Ident(kind)) => Some(kind.to_ascii_lowercase()),
        _ => None,
    };
    let Some(kind) = kind.filter(|kind| kind != "not") else {
        return match all.is_empty() {
            true => Ok(Condition::Always(true)),
            false => Media::read(part, &leaf),
        };
    };
    if !TYPES.contains(&kind.as_str()) {
        return Err(format!("@media cannot read {kind}; {MEDIA}"));
    }
    let mut held = vec![Condition::Always(kind == "all" || kind == "screen")];
    let rest: Vec<Token> = all[prefix + 1..]
        .iter()
        .map(|word| (*word).clone())
        .collect();
    match rest.split_first() {
        None => {}
        Some((and, rest)) if named(Some(&and), "and") => held.push(Media::read(rest, &leaf)?),
        Some((other, _)) => return Err(format!("@media cannot read {other}; {MEDIA}")),
    }
    let whole = Condition::All(held);
    Ok(match named(all.first(), "not") {
        true => Condition::Not(Box::new(whole)),
        false => whole,
    })
}

const MEDIA: &str = "use (min-width: …), (max-width: …), (width >= …), (prefers-color-scheme: dark) or (prefers-reduced-motion: reduce)";

const FIXED: &[(&str, &str)] = &[
    ("hover", "hover"),
    ("any-hover", "hover"),
    ("pointer", "fine"),
    ("any-pointer", "fine"),
    ("prefers-reduced-transparency", "no-preference"),
    ("prefers-reduced-data", "no-preference"),
    ("forced-colors", "none"),
    ("scripting", "enabled"),
    ("update", "fast"),
    ("overflow-block", "scroll"),
    ("overflow-inline", "scroll"),
    ("color-gamut", "srgb"),
    ("dynamic-range", "standard"),
    ("video-dynamic-range", "standard"),
    ("display-mode", "browser"),
    ("device-posture", "continuous"),
    ("scan", "progressive"),
    ("grid", "0"),
    ("monochrome", "0"),
    ("color-index", "0"),
    ("horizontal-viewport-segments", "1"),
    ("vertical-viewport-segments", "1"),
    ("-webkit-transform-3d", "1"),
];

const UNSET: [&str; 3] = ["no-preference", "none", "0"];

fn leaf(token: &Token) -> Result<Media, String> {
    match token {
        Token::Group('(', inner) => feature(inner),
        other => Err(format!("@media cannot read {other}; {MEDIA}")),
    }
}

fn feature(inner: &[Token]) -> Result<Media, String> {
    let parts = words(inner);
    if let Some(media) = sized(inner, true)? {
        return Ok(media);
    }
    let bad = || format!("@media ({}) is not supported; {MEDIA}", print(inner));
    let (name, value) = match parts.as_slice() {
        [Token::Ident(name)] => (name.to_ascii_lowercase(), None),
        [Token::Ident(name), Token::Colon, value] => {
            let value = value.to_string().to_ascii_lowercase();
            (name.to_ascii_lowercase(), Some(value))
        }
        _ => return Err(bad()),
    };
    let asked = |on: &str, off: &str, feature: fn(bool) -> Feature| match value.as_deref() {
        None => Ok(Condition::Leaf(feature(true))),
        Some(value) if value == on => Ok(Condition::Leaf(feature(true))),
        Some(value) if value == off => Ok(Condition::Leaf(feature(false))),
        Some("less" | "custom") if on == "more" => Ok(Condition::Always(false)),
        _ => Err(bad()),
    };
    match name.as_str() {
        "prefers-color-scheme" if value.is_none() => Ok(Condition::Always(true)),
        "prefers-color-scheme" => asked("dark", "light", Feature::Dark),
        "prefers-reduced-motion" => asked("reduce", "no-preference", Feature::Reduced),
        "prefers-contrast" => asked("more", "no-preference", Feature::Contrast),
        "inverted-colors" => asked("inverted", "none", Feature::Inverted),
        "orientation" => {
            let upright = Condition::Leaf(Feature::Size(Measure::Ratio, '<', true, 1.0));
            match value.as_deref() {
                None => Ok(Condition::Always(true)),
                Some("portrait") => Ok(upright),
                Some("landscape") => Ok(Condition::Not(Box::new(upright))),
                _ => Err(bad()),
            }
        }
        name => {
            let (_, held) = FIXED
                .iter()
                .find(|(known, _)| *known == name)
                .ok_or_else(bad)?;
            Ok(Condition::Always(match value {
                Some(value) => value == *held,
                None => !UNSET.contains(held),
            }))
        }
    }
}

fn measure(name: &str) -> Option<Measure> {
    Some(match name.strip_prefix("device-").unwrap_or(name) {
        "width" => Measure::Width,
        "height" => Measure::Height,
        "inline-size" => Measure::Inline,
        "block-size" => Measure::Block,
        "aspect-ratio" => Measure::Ratio,
        "resolution" | "-webkit-device-pixel-ratio" => Measure::Scale,
        "color" => Measure::Depth,
        _ => return None,
    })
}

fn amount(measure: Measure, value: &[Token]) -> Result<f64, String> {
    let context = Context::default();
    match measure {
        Measure::Width | Measure::Height | Measure::Inline | Measure::Block => px(value, &context),
        Measure::Ratio => {
            let halves = split(value, &Token::Delim('/')).into_iter();
            let halves = halves.map(|half| match evaluate(half, &context)? {
                Quantity::Number(number) => Ok(number),
                _ => Err("a ratio is two numbers, for example 16 / 9".to_owned()),
            });
            match halves.collect::<Result<Vec<_>, _>>()?.as_slice() {
                [ratio] => Ok(*ratio),
                [width, height] => Ok(width / height),
                _ => Err("a ratio is two numbers, for example 16 / 9".into()),
            }
        }
        Measure::Scale => match value {
            [Token::Number(scale)] => Ok(*scale),
            [Token::Dimension(number, unit)] => match unit.as_str() {
                "x" | "dppx" => Ok(*number),
                "dpi" => Ok(number / 96.0),
                "dpcm" => Ok(number / 96.0 * 2.54),
                _ => Err("a resolution is in x, dppx, dpi or dpcm".into()),
            },
            _ => Err("a resolution is in x, dppx, dpi or dpcm".into()),
        },
        Measure::Depth => match evaluate(value, &context)? {
            Quantity::Number(number) => Ok(number),
            _ => Err("a colour depth is a whole number".into()),
        },
    }
}

pub fn sized(inner: &[Token], screen: bool) -> Result<Option<Media>, String> {
    let parts = words(inner);
    let leaf =
        |measure, how, equal, limit| Condition::Leaf(Feature::Size(measure, how, equal, limit));
    let known = |name: &str| {
        let own = screen || !matches!(name, "resolution" | "color");
        measure(name).filter(|_| own)
    };
    if let [Token::Ident(name), rest @ ..] = parts.as_slice() {
        let name = name.to_ascii_lowercase();
        let name = name
            .strip_prefix("-webkit-min-device")
            .map_or(name.clone(), |rest| format!("min--webkit-device{rest}"));
        let name = name
            .strip_prefix("-webkit-max-device")
            .map_or(name.clone(), |rest| format!("max--webkit-device{rest}"));
        let (how, plain) = match (name.strip_prefix("min-"), name.strip_prefix("max-")) {
            (Some(rest), _) => ('>', rest),
            (_, Some(rest)) => ('<', rest),
            _ => ('=', name.as_str()),
        };
        match (rest, known(plain)) {
            ([], Some(measure)) if how == '=' => return Ok(Some(leaf(measure, '>', false, 0.0))),
            ([Token::Colon, value @ ..], Some(measure)) if !value.is_empty() => {
                let value: Vec<Token> = value.iter().map(|word| (*word).clone()).collect();
                return Ok(Some(leaf(measure, how, true, amount(measure, &value)?)));
            }
            _ => {}
        }
    }
    let mut sides: Vec<Vec<Token>> = vec![Vec::new()];
    let mut signs: Vec<(char, bool)> = Vec::new();
    for word in parts {
        match (word, signs.last_mut()) {
            (Token::Delim('='), Some(last)) if sides.last().is_some_and(Vec::is_empty) => {
                last.1 = true;
            }
            (Token::Delim(sign @ ('<' | '>' | '=')), _) => {
                signs.push((*sign, *sign == '='));
                sides.push(Vec::new());
            }
            (word, _) => {
                if let Some(side) = sides.last_mut() {
                    side.push(word.clone());
                }
            }
        }
    }
    let name = |side: &[Token]| match side {
        [Token::Ident(name)] => known(&name.to_ascii_lowercase()),
        _ => None,
    };
    let flip = |how: char| match how {
        '<' => '>',
        '>' => '<',
        how => how,
    };
    Ok(Some(match (sides.as_slice(), signs.as_slice()) {
        ([left, right], [(how, equal)]) => match (name(left), name(right)) {
            (Some(measure), None) => leaf(measure, *how, *equal, amount(measure, right)?),
            (None, Some(measure)) => leaf(measure, flip(*how), *equal, amount(measure, left)?),
            _ => return Ok(None),
        },
        ([low, middle, high], [(first, a), (second, b)]) if first == second && *first != '=' => {
            let Some(measure) = name(middle) else {
                return Ok(None);
            };
            Condition::All(vec![
                leaf(measure, flip(*first), *a, amount(measure, low)?),
                leaf(measure, *second, *b, amount(measure, high)?),
            ])
        }
        _ => return Ok(None),
    }))
}
