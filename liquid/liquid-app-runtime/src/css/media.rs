use super::property::px;
use super::tokens::{Token, print, split, words};
use super::value::Context;

#[derive(Debug)]
pub struct Media(Vec<Vec<(bool, Condition)>>);

#[derive(Debug)]
enum Condition {
    Always(bool),
    Width(char, bool, f64),
    Height(char, bool, f64),
    Dark(bool),
    Reduced(bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub width: f64,
    pub height: f64,
    pub dark: bool,
    pub reduced: bool,
}

impl Media {
    pub fn holds(&self, screen: Screen) -> bool {
        self.0.iter().any(|all| {
            all.iter().all(|(wanted, condition)| {
                let compare = |held: f64, how: char, equal: bool, limit: f64| {
                    (equal && held == limit)
                        || (how == '<' && held < limit)
                        || (how == '>' && held > limit)
                };
                let held = match condition {
                    Condition::Always(held) => *held,
                    Condition::Width(how, equal, limit) => {
                        compare(screen.width, *how, *equal, *limit)
                    }
                    Condition::Height(how, equal, limit) => {
                        compare(screen.height, *how, *equal, *limit)
                    }
                    Condition::Dark(dark) => screen.dark == *dark,
                    Condition::Reduced(reduced) => screen.reduced == *reduced,
                };
                held == *wanted
            })
        })
    }
}

pub fn query(tokens: &[Token]) -> Result<Media, String> {
    let context = Context::default();
    let alternatives = split(tokens, &Token::Comma).into_iter().flat_map(|part| {
        let or = Token::Ident("or".into());
        split(part, &or)
    });
    let mut all = Vec::new();
    for part in alternatives {
        let (mut conditions, mut wanted) = (Vec::new(), true);
        for word in words(part) {
            match word {
                Token::Ident(not) if not == "not" => wanted = false,
                Token::Ident(word) if word == "and" || word == "only" => {}
                Token::Ident(word) if word == "screen" || word == "all" => {
                    conditions.push((
                        std::mem::replace(&mut wanted, true),
                        Condition::Always(true),
                    ));
                }
                Token::Ident(word) if word == "print" => {
                    conditions.push((
                        std::mem::replace(&mut wanted, true),
                        Condition::Always(false),
                    ));
                }
                Token::Group('(', inner) => {
                    let wanted = std::mem::replace(&mut wanted, true);
                    for condition in condition(inner, &context)? {
                        conditions.push((wanted, condition));
                    }
                }
                other => return Err(format!("@media cannot read {other}; {MEDIA}")),
            }
        }
        all.push(conditions);
    }
    Ok(Media(all))
}

const MEDIA: &str = "use (min-width: …), (max-width: …), (width >= …), (prefers-color-scheme: dark) or (prefers-reduced-motion: reduce)";

fn condition(inner: &[Token], context: &Context) -> Result<Vec<Condition>, String> {
    let parts = words(inner);
    if let [Token::Ident(name), Token::Colon, value] = parts.as_slice() {
        let word = value.to_string();
        let size = || px(std::slice::from_ref(*value), context);
        return Ok(vec![match (name.as_str(), word.as_str()) {
            ("min-width", _) => Condition::Width('>', true, size()?),
            ("max-width", _) => Condition::Width('<', true, size()?),
            ("min-height", _) => Condition::Height('>', true, size()?),
            ("max-height", _) => Condition::Height('<', true, size()?),
            ("prefers-color-scheme", "dark") => Condition::Dark(true),
            ("prefers-color-scheme", "light") => Condition::Dark(false),
            ("prefers-reduced-motion", "reduce") => Condition::Reduced(true),
            ("prefers-reduced-motion", "no-preference") => Condition::Reduced(false),
            ("hover" | "any-hover", "hover") | ("pointer" | "any-pointer", "fine") => {
                Condition::Always(true)
            }
            ("hover" | "any-hover", "none") | ("pointer" | "any-pointer", "coarse") => {
                Condition::Always(false)
            }
            _ => return Err(format!("@media ({name}: {word}) is not supported; {MEDIA}")),
        }]);
    }
    let mut sides: Vec<Vec<Token>> = vec![Vec::new()];
    let mut signs: Vec<(char, bool)> = Vec::new();
    for word in parts {
        match (word, signs.last_mut()) {
            (Token::Delim(sign @ ('<' | '>')), _) => {
                signs.push((*sign, false));
                sides.push(Vec::new());
            }
            (Token::Delim('='), Some(last)) if sides.last().is_some_and(Vec::is_empty) => {
                last.1 = true
            }
            (word, _) => {
                if let Some(side) = sides.last_mut() {
                    side.push(word.clone());
                }
            }
        }
    }
    let bad = || format!("@media ({}) is not supported; {MEDIA}", print(inner));
    let name = |side: &[Token]| match side {
        [Token::Ident(name)] if name == "width" || name == "height" => Some(name.clone()),
        _ => None,
    };
    let make = |name: &str, how: char, equal: bool, limit: f64| match name {
        "width" => Condition::Width(how, equal, limit),
        _ => Condition::Height(how, equal, limit),
    };
    let flip = |how: char| if how == '<' { '>' } else { '<' };
    match (sides.as_slice(), signs.as_slice()) {
        ([left, right], [(how, equal)]) => match (name(left), name(right)) {
            (Some(name), None) => Ok(vec![make(&name, *how, *equal, px(right, context)?)]),
            (None, Some(name)) => Ok(vec![make(&name, flip(*how), *equal, px(left, context)?)]),
            _ => Err(bad()),
        },
        ([low, middle, high], [(first, a), (second, b)]) if first == second => {
            let name = name(middle).ok_or_else(bad)?;
            Ok(vec![
                make(&name, flip(*first), *a, px(low, context)?),
                make(&name, *second, *b, px(high, context)?),
            ])
        }
        _ => Err(bad()),
    }
}
