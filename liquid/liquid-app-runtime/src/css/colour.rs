use super::colour_space::{Way, from_srgb, linear, to_srgb};
use super::tokens::{Token, print, split, trimmed, words};
use super::value::{Context, NO_COLOUR, Quantity, UNWRITTEN, evaluate};

pub type Rgba = [f64; 4];

const NAMED: &str = include_str!("colours.txt");
const SYSTEM: &str = include_str!("system_colours.txt");
const HINT: &str = "use #rrggbb, rgb(), hsl(), hwb(), lab(), lch(), oklab(), oklch(), color(), color-mix(), light-dark(), a colour name or var(--liquid-accent)";

pub fn hex(colour: Rgba) -> String {
    let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    let [r, g, b, a] = colour.map(byte);
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

#[derive(Clone, Debug)]
pub struct Shade {
    pub rgba: Rgba,
    pub space: String,
    pub own: [f64; 3],
    pub none: [bool; 4],
}

impl Shade {
    fn plain(rgba: Rgba) -> Self {
        Self {
            rgba,
            space: "srgb".to_owned(),
            own: [rgba[0], rgba[1], rgba[2]],
            none: [false; 4],
        }
    }
}

pub fn parse(token: &Token, context: &Context) -> Result<Rgba, String> {
    read(token, context).map(|shade| shade.rgba)
}

pub fn read(token: &Token, context: &Context) -> Result<Shade, String> {
    let rgba = match token {
        Token::Hash(digits) => from_hex(digits).ok_or_else(|| format!("#{digits} {NO_COLOUR}"))?,
        Token::Ident(name) => {
            let lower = name.to_ascii_lowercase();
            match lower.as_str() {
                "transparent" => [0.0; 4],
                "currentcolor" => context.colour,
                _ => named(&lower)
                    .or_else(|| system(&lower, context.dark))
                    .ok_or_else(|| format!("{name} is not a colour; {HINT}"))?,
            }
        }
        Token::Function(name, args) => return function(name, args, context),
        other => return Err(format!("{other} {UNWRITTEN}")),
    };
    Ok(Shade::plain(rgba))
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
        "lab" | "lch" | "oklab" | "oklch" | "color" | "color-mix" | "alpha" => true,
        _ => false,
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

fn function(name: &str, args: &[Token], context: &Context) -> Result<Shade, String> {
    let bad = || format!("{name}() {UNWRITTEN}");
    match name {
        "color-mix" => return mix(args, context).map(Shade::plain),
        "contrast-color" => {
            let [r, g, b, _] = parse(single(trimmed(args))?, context)?;
            let light = 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
            let white = if light + 0.05 < (0.05 * 1.05_f64).sqrt() {
                1.0
            } else {
                0.0
            };
            return Ok(Shade::plain([white, white, white, 1.0]));
        }
        "light-dark" => {
            let both = split(args, &Token::Comma);
            let [light, dark] = both.as_slice() else {
                return Err(bad());
            };
            let (light, dark) = (
                read(single(light)?, context)?,
                read(single(dark)?, context)?,
            );
            return Ok(if context.dark { dark } else { light });
        }
        _ => {}
    }
    let (parts, legacy) = separated(name, args).ok_or_else(bad)?;
    let mut parts = parts.as_slice();
    let mut origin = None;
    if let [Token::Ident(from), given, rest @ ..] = parts
        && from == "from"
        && !legacy
    {
        origin = Some(parse(given, context)?);
        parts = rest;
    }
    let (space, wholes) = match (name, parts.first()) {
        ("rgb" | "rgba", _) => ("srgb".to_owned(), [255.0; 3]),
        ("hsl" | "hsla", _) => ("hsl".to_owned(), [360.0, 100.0, 100.0]),
        ("hwb", _) => ("hwb".to_owned(), [360.0, 100.0, 100.0]),
        ("oklab", _) => ("oklab".to_owned(), [1.0, 0.4, 0.4]),
        ("oklch", _) => ("oklch".to_owned(), [1.0, 0.4, 360.0]),
        ("lab", _) => ("lab".to_owned(), [100.0, 125.0, 125.0]),
        ("lch", _) => ("lch".to_owned(), [100.0, 150.0, 360.0]),
        ("color", Some(Token::Ident(space))) => {
            parts = &parts[1..];
            (space.to_ascii_lowercase(), [1.0; 3])
        }
        ("color", _) => return Err(bad()),
        ("alpha", _) if origin.is_some() => ("srgb".to_owned(), [255.0; 3]),
        _ => return Err(format!("{name}() is not a colour; {HINT}")),
    };
    let own = ["lab", "lch", "oklab", "oklch", "hsl", "hwb"];
    if name == "color" && own.contains(&space.as_str()) {
        return Err(format!("write {space}(…) instead of color({space} …)"));
    }
    let unknown = || format!("color({space} …) {UNWRITTEN}");
    let scale = if space == "srgb" && name != "color" {
        255.0
    } else {
        1.0
    };
    let mut given = parts.to_vec();
    if let Some([r, g, b, alpha]) = origin {
        let own = from_srgb(&space, [r, g, b]).ok_or_else(unknown)?;
        let names = channels(name, &space);
        let held: Vec<(&str, f64)> = names
            .into_iter()
            .zip(own.map(|value| value * scale))
            .chain([("alpha", alpha)])
            .collect();
        if name == "alpha" {
            let words = names.map(|name| Token::Ident(name.to_owned()));
            given.splice(0..0, words);
        }
        given = named_values(&given, &held);
    }
    let (three, alpha) = match given.as_slice() {
        [r, g, b] => ([r, g, b], None),
        [r, g, b, Token::Delim('/'), alpha] => ([r, g, b], Some(alpha)),
        _ => return Err(bad()),
    };
    let evaluated = |token: &Token| match token {
        Token::Ident(none) if none == "none" && !legacy => Ok(None),
        Token::Ident(_) => Err(bad()),
        token => evaluate(std::slice::from_ref(token), context).map(Some),
    };
    let mut kinds = Vec::new();
    let mut held = [0.0; 4];
    let mut none = [false; 4];
    for (index, token) in three.into_iter().enumerate() {
        let turns = wholes[index] == 360.0;
        held[index] = match evaluated(token)? {
            None => {
                none[index] = true;
                0.0
            }
            Some(Quantity::Angle(degrees)) if turns => degrees,
            Some(Quantity::Number(number)) if turns => number,
            Some(Quantity::Number(number)) => {
                kinds.push(false);
                number
            }
            Some(Quantity::Percent(share)) if !turns => {
                kinds.push(true);
                share / 100.0 * wholes[index]
            }
            _ => return Err(bad()),
        } / scale;
    }
    if legacy && (kinds.contains(&!kinds[0]) || (space == "hsl" && !kinds[0])) {
        return Err(bad());
    }
    held[3] = match alpha.map(evaluated) {
        None => origin.map_or(1.0, |origin| origin[3]),
        Some(found) => match found? {
            None => {
                none[3] = true;
                0.0
            }
            Some(Quantity::Number(number)) => number.clamp(0.0, 1.0),
            Some(Quantity::Percent(share)) => (share / 100.0).clamp(0.0, 1.0),
            _ => return Err(bad()),
        },
    };
    let [mut one, mut two, mut three, alpha] = held;
    match name {
        "rgb" | "rgba" if origin.is_none() => {
            [one, two, three] = [one, two, three].map(|value| value.clamp(0.0, 1.0));
        }
        "hsl" | "hsla" if origin.is_none() => {
            (two, three) = (two.clamp(0.0, 100.0), three.clamp(0.0, 100.0));
        }
        "lab" | "lch" | "oklab" | "oklch" => {
            one = one.clamp(0.0, wholes[0]);
            if name.ends_with("ch") {
                two = two.max(0.0);
            }
        }
        _ => {}
    }
    let own = [one, two, three];
    let [r, g, b] = to_srgb(&space, own).ok_or_else(unknown)?;
    Ok(Shade {
        rgba: [r, g, b, alpha],
        space,
        own,
        none,
    })
}

fn separated(name: &str, args: &[Token]) -> Option<(Vec<Token>, bool)> {
    if !args.contains(&Token::Comma) {
        return Some((words(args).into_iter().cloned().collect(), false));
    }
    let mut parts = Vec::new();
    for part in split(args, &Token::Comma) {
        match words(part).as_slice() {
            [one] => parts.push((*one).clone()),
            _ => return None,
        }
    }
    if parts.len() == 4 {
        parts.insert(3, Token::Delim('/'));
    }
    matches!(name, "rgb" | "rgba" | "hsl" | "hsla").then_some((parts, true))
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
        _ => Err(format!("{} {UNWRITTEN}", print(tokens))),
    }
}

fn mix(args: &[Token], context: &Context) -> Result<Rgba, String> {
    let bad = || format!("color-mix() {UNWRITTEN}");
    let mut parts = split(args, &Token::Comma);
    let head = parts.first().map(|head| words(head)).unwrap_or_default();
    let way = match head.as_slice() {
        [Token::Ident(word), rest @ ..] if word == "in" => {
            let (way, used) = Way::read(rest)?;
            if used != rest.len() {
                return Err(bad());
            }
            parts.remove(0);
            way
        }
        _ => Way::new("oklab"),
    };
    let [first, second] = parts.as_slice() else {
        return Err(bad());
    };
    let side = |tokens: &[Token]| -> Result<(Shade, Option<f64>), String> {
        let words = words(tokens);
        let share = |word: &Token| match evaluate(std::slice::from_ref(word), context) {
            Ok(Quantity::Percent(share)) if (0.0..=100.0).contains(&share) => Some(share / 100.0),
            _ => None,
        };
        let (colour, share) = match words.as_slice() {
            [colour] => (*colour, None),
            [one, two] => match (share(one), share(two)) {
                (Some(share), None) => (*two, Some(share)),
                (None, Some(share)) => (*one, Some(share)),
                _ => return Err(bad()),
            },
            _ => return Err(bad()),
        };
        Ok((read(colour, context)?, share))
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
        return Ok([0.0; 4]);
    }
    let [r, g, blue, alpha] = way.blend(&a, &b, second / sum);
    Ok([r, g, blue, alpha * sum.min(1.0)])
}
