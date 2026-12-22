use super::colour_space::{SPACES, Way, from_srgb, linear, to_srgb};
use super::tokens::{Token, split, trimmed, words};
use super::value::{Context, Quantity, evaluate};

pub type Rgba = [f64; 4];

const NAMED: &str = include_str!("colours.txt");
const SYSTEM: &str = include_str!("system_colours.txt");
const HINT: &str = "use #rrggbb, rgb(), hsl(), hwb(), lab(), lch(), oklab(), oklch(), color(), color-mix(), light-dark(), a colour name or var(--liquid-accent)";

pub fn hex(colour: Rgba) -> String {
    let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    let [r, g, b, a] = colour.map(byte);
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

pub fn parse(token: &Token, context: &Context) -> Result<Rgba, String> {
    match token {
        Token::Hash(digits) => from_hex(digits).ok_or_else(|| format!("#{digits} is not a colour")),
        Token::Ident(name) => {
            let lower = name.to_ascii_lowercase();
            match lower.as_str() {
                "transparent" => Ok([0.0; 4]),
                "currentcolor" => Ok(context.colour),
                _ => named(&lower)
                    .or_else(|| system(&lower, context.dark))
                    .ok_or_else(|| format!("{name} is not a colour; {HINT}")),
            }
        }
        Token::Function(name, args) => function(name, args, context),
        other => Err(format!("{other} is not a colour; {HINT}")),
    }
}

pub fn modern(token: &Token) -> bool {
    let Token::Function(name, args) = token else {
        return false;
    };
    match name.as_str() {
        "light-dark" => words(args).into_iter().any(modern),
        "rgb" | "rgba" | "hsl" | "hsla" | "hwb" => {
            matches!(words(args).first(), Some(Token::Ident(from)) if from == "from")
        }
        "contrast-color" => false,
        _ => true,
    }
}

pub fn from_hex(digits: &str) -> Option<Rgba> {
    let digits = digits.as_bytes();
    let nibble = |index: usize| (*digits.get(index)? as char).to_digit(16);
    let channel = |index: usize| {
        let value = match digits.len() {
            3 | 4 => nibble(index)? * 17,
            _ => nibble(index * 2)? * 16 + nibble(index * 2 + 1)?,
        };
        Some(f64::from(value) / 255.0)
    };
    let alpha = match digits.len() {
        4 | 8 => channel(3)?,
        3 | 6 => 1.0,
        _ => return None,
    };
    Some([channel(0)?, channel(1)?, channel(2)?, alpha])
}

fn named(name: &str) -> Option<Rgba> {
    let entry = NAMED
        .split_whitespace()
        .find_map(|entry| entry.strip_prefix(name)?.strip_prefix(':'));
    from_hex(entry?)
}

fn system(name: &str, dark: bool) -> Option<Rgba> {
    let mut entries = SYSTEM.split_whitespace();
    let both = entries.find_map(|entry| entry.strip_prefix(name)?.strip_prefix(':'))?;
    let (light, night) = both.split_once(':')?;
    from_hex(if dark { night } else { light })
}

fn function(name: &str, args: &[Token], context: &Context) -> Result<Rgba, String> {
    match name {
        "color-mix" => return mix(args, context),
        "contrast-color" => {
            let [r, g, b, _] = parse(single(trimmed(args))?, context)?;
            let light = 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
            let white = if light + 0.05 < (0.05 * 1.05_f64).sqrt() {
                1.0
            } else {
                0.0
            };
            return Ok([white, white, white, 1.0]);
        }
        "light-dark" => {
            let both = split(args, &Token::Comma);
            let [light, dark] = both.as_slice() else {
                return Err("light-dark() takes two colours".into());
            };
            let chosen = if context.dark { dark } else { light };
            return parse(single(chosen)?, context);
        }
        _ => {}
    }
    let mut parts: Vec<Token> = words(args)
        .into_iter()
        .filter(|token| **token != Token::Comma)
        .cloned()
        .collect();
    let from = match parts.as_slice() {
        [Token::Ident(from), origin, ..] if from == "from" => {
            let origin = parse(origin, context)?;
            parts.drain(..2);
            Some(origin)
        }
        _ => None,
    };
    let (space, wholes) = match (name, parts.first()) {
        ("rgb" | "rgba", _) => ("srgb".to_owned(), [255.0; 3]),
        ("hsl" | "hsla", _) => ("hsl".to_owned(), [360.0, 100.0, 100.0]),
        ("hwb", _) => ("hwb".to_owned(), [360.0, 100.0, 100.0]),
        ("oklab", _) => ("oklab".to_owned(), [1.0, 0.4, 0.4]),
        ("oklch", _) => ("oklch".to_owned(), [1.0, 0.4, 360.0]),
        ("lab", _) => ("lab".to_owned(), [100.0, 125.0, 125.0]),
        ("lch", _) => ("lch".to_owned(), [100.0, 150.0, 360.0]),
        ("color", Some(Token::Ident(space))) => {
            let space = space.to_ascii_lowercase();
            parts.remove(0);
            (space, [1.0; 3])
        }
        ("alpha", _) => ("srgb".to_owned(), [255.0; 3]),
        _ => return Err(format!("{name}() is not a colour; {HINT}")),
    };
    if name == "color"
        && matches!(
            space.as_str(),
            "lab" | "lch" | "oklab" | "oklch" | "hsl" | "hwb"
        )
    {
        return Err(format!("write {space}(…) instead of color({space} …)"));
    }
    let scale = if space == "srgb" && name != "color" {
        255.0
    } else {
        1.0
    };
    let given = parts.len();
    if let Some([r, g, b, alpha]) = from {
        let own = from_srgb(&space, [r, g, b])
            .ok_or_else(|| format!("color({space} …) is not supported; use {SPACES}"))?;
        let names = channels(name, &space);
        let held: Vec<(&str, f64)> = names
            .into_iter()
            .zip(own.map(|value| value * scale))
            .chain([("alpha", alpha)])
            .collect();
        if name == "alpha" {
            let words = names.map(|name| Token::Ident(name.to_owned()));
            parts.splice(0..0, words);
        }
        parts = named_values(&parts, &held);
    }
    let slash = parts.iter().position(|token| *token == Token::Delim('/'));
    let alpha = match (slash, from) {
        (Some(slash), _) => {
            parts.remove(slash);
            None
        }
        (None, Some(origin)) => Some(origin[3]),
        _ => None,
    };
    let bad = || format!("{name}() needs three channels and an optional alpha; {HINT}");
    if !(3..=4).contains(&parts.len()) || (name == "alpha" && (from.is_none() || given > 2)) {
        return Err(bad());
    }
    let read = |index: usize, whole: f64| -> Result<f64, String> {
        let Some(token) = parts.get(index) else {
            return Ok(1.0);
        };
        if matches!(token, Token::Ident(none) if none == "none") {
            return Ok(0.0);
        }
        match evaluate(std::slice::from_ref(token), context)? {
            Quantity::Number(number) => Ok(number),
            Quantity::Angle(degrees) if whole == 360.0 => Ok(degrees),
            Quantity::Percent(share) => Ok(share / 100.0 * whole),
            _ => Err(bad()),
        }
    };
    let alpha = match alpha {
        Some(alpha) => alpha,
        None => read(3, 1.0)?.clamp(0.0, 1.0),
    };
    let mut held = [
        read(0, wholes[0])?,
        read(1, wholes[1])?,
        read(2, wholes[2])?,
    ];
    held = held.map(|value| value / scale);
    match name {
        "rgb" | "rgba" if from.is_none() => held = held.map(|value| value.clamp(0.0, 1.0)),
        "hsl" | "hsla" if from.is_none() => {
            held[1] = held[1].clamp(0.0, 100.0);
            held[2] = held[2].clamp(0.0, 100.0);
        }
        "lab" | "lch" | "oklab" | "oklch" => {
            held[0] = held[0].clamp(0.0, wholes[0]);
            if name.ends_with("ch") {
                held[1] = held[1].max(0.0);
            }
        }
        _ => {}
    }
    let [r, g, b] = to_srgb(&space, held)
        .ok_or_else(|| format!("color({space} …) is not supported; use {SPACES}"))?;
    Ok([r, g, b, alpha])
}

fn channels(name: &str, space: &str) -> [&'static str; 3] {
    match name {
        "hsl" | "hsla" => ["h", "s", "l"],
        "hwb" => ["h", "w", "b"],
        "lab" | "oklab" => ["l", "a", "b"],
        "lch" | "oklch" => ["l", "c", "h"],
        _ if space.starts_with("xyz") => ["x", "y", "z"],
        _ => ["r", "g", "b"],
    }
}

fn named_values(tokens: &[Token], held: &[(&str, f64)]) -> Vec<Token> {
    let one = |token: &Token| match token {
        Token::Ident(word) => match held.iter().find(|(name, _)| name == word) {
            Some((_, value)) => Token::Number(*value),
            None => token.clone(),
        },
        Token::Function(name, args) => Token::Function(name.clone(), named_values(args, held)),
        Token::Group(open, inner) => Token::Group(*open, named_values(inner, held)),
        token => token.clone(),
    };
    tokens.iter().map(one).collect()
}

fn single(tokens: &[Token]) -> Result<&Token, String> {
    match tokens {
        [token] => Ok(token),
        _ => Err(format!("a colour is one value; {HINT}")),
    }
}

fn mix(args: &[Token], context: &Context) -> Result<Rgba, String> {
    let mut parts = split(args, &Token::Comma);
    let head = parts.first().map(|head| words(head)).unwrap_or_default();
    let way = match head.as_slice() {
        [Token::Ident(word), rest @ ..] if word == "in" => {
            let (way, used) = Way::read(rest)?;
            if used != rest.len() {
                return Err("color-mix() is color-mix(in oklab, <colour> 30%, <colour>)".into());
            }
            parts.remove(0);
            way
        }
        _ => Way::new("oklab"),
    };
    let [first, second] = parts.as_slice() else {
        return Err("color-mix() is color-mix(in oklab, <colour> 30%, <colour>)".into());
    };
    let side = |tokens: &[Token]| -> Result<(Rgba, Option<f64>), String> {
        let (mut colour, mut share) = (None, None);
        for word in words(tokens) {
            match (word, evaluate(std::slice::from_ref(word), context)) {
                (_, Ok(Quantity::Percent(percent))) => {
                    share = Some((percent / 100.0).clamp(0.0, 1.0));
                }
                (word, _) => colour = Some(parse(word, context)?),
            }
        }
        Ok((colour.ok_or("color-mix() needs two colours")?, share))
    };
    let ((a, first), (b, second)) = (side(trimmed(first))?, side(trimmed(second))?);
    let (first, second) = match (first, second) {
        (None, None) => (0.5, 0.5),
        (Some(first), None) => (first, 1.0 - first),
        (None, Some(second)) => (1.0 - second, second),
        (Some(first), Some(second)) => (first, second),
    };
    let sum = first + second;
    if sum <= 0.0 {
        return Err("color-mix() shares add up to 0%".into());
    }
    let [r, g, blue, alpha] = way.blend(a, b, second / sum);
    Ok([r, g, blue, alpha * sum.min(1.0)])
}
