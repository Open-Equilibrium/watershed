use super::colour_space::{blend, from_hsl, from_lab, from_oklab, gamma, linear};
use super::tokens::{Token, split, trimmed, words};
use super::value::{Context, Quantity, evaluate};

pub type Rgba = [f64; 4];

const NAMED: &str = include_str!("colours.txt");
const HINT: &str = "use #rrggbb, rgb(), hsl(), hwb(), lab(), lch(), oklab(), oklch(), color(srgb …), color-mix(), light-dark(), a colour name or var(--liquid-accent)";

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
                _ => named(&lower).ok_or_else(|| format!("{name} is not a colour; {HINT}")),
            }
        }
        Token::Function(name, args) => function(name, args, context),
        other => Err(format!("{other} is not a colour; {HINT}")),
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

fn function(name: &str, args: &[Token], context: &Context) -> Result<Rgba, String> {
    match name {
        "color-mix" => return mix(args, context),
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
    if parts.first() == Some(&Token::Ident("from".into())) {
        return Err(format!(
            "{name}(from …) is not supported; use color-mix(in srgb, <colour> 60%, transparent)"
        ));
    }
    let space = match (name, parts.first()) {
        ("color", Some(Token::Ident(space))) => {
            let space = space.clone();
            parts.remove(0);
            space
        }
        _ => String::new(),
    };
    let slash = parts.iter().position(|token| *token == Token::Delim('/'));
    if let Some(slash) = slash {
        parts.remove(slash);
    }
    let bad = || format!("{name}() needs three channels and an optional alpha; {HINT}");
    if !(3..=4).contains(&parts.len()) {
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
            Quantity::Angle(degrees) => Ok(degrees),
            Quantity::Percent(share) => Ok(share / 100.0 * whole),
            _ => Err(bad()),
        }
    };
    let alpha = read(3, 1.0)?.clamp(0.0, 1.0);
    let opaque = |[r, g, b]: [f64; 3]| [r, g, b, alpha];
    match name {
        "rgb" | "rgba" => {
            let channel = |index| Ok::<_, String>((read(index, 255.0)? / 255.0).clamp(0.0, 1.0));
            Ok([channel(0)?, channel(1)?, channel(2)?, alpha])
        }
        "hsl" | "hsla" => {
            let share = |index| Ok::<_, String>((read(index, 100.0)? / 100.0).clamp(0.0, 1.0));
            Ok(opaque(from_hsl(read(0, 360.0)?, share(1)?, share(2)?)))
        }
        "hwb" => {
            let (white, black) = (read(1, 100.0)? / 100.0, read(2, 100.0)? / 100.0);
            let sum = (white + black).max(1.0);
            let pure = from_hsl(read(0, 360.0)?, 1.0, 0.5);
            Ok(opaque(pure.map(|value| {
                value * (1.0 - (white + black) / sum) + white / sum
            })))
        }
        "oklab" => Ok(opaque(from_oklab([
            read(0, 1.0)?,
            read(1, 0.4)?,
            read(2, 0.4)?,
        ]))),
        "oklch" => {
            let (chroma, hue) = (read(1, 0.4)?, read(2, 360.0)?.to_radians());
            Ok(opaque(from_oklab([
                read(0, 1.0)?,
                chroma * hue.cos(),
                chroma * hue.sin(),
            ])))
        }
        "lab" => Ok(opaque(from_lab([
            read(0, 100.0)?,
            read(1, 125.0)?,
            read(2, 125.0)?,
        ]))),
        "lch" => {
            let (chroma, hue) = (read(1, 150.0)?, read(2, 360.0)?.to_radians());
            Ok(opaque(from_lab([
                read(0, 100.0)?,
                chroma * hue.cos(),
                chroma * hue.sin(),
            ])))
        }
        "color" => {
            let rgb = [read(0, 1.0)?, read(1, 1.0)?, read(2, 1.0)?];
            match space.as_str() {
                "srgb" => Ok(opaque(rgb)),
                "srgb-linear" => Ok(opaque(rgb.map(gamma))),
                "display-p3" => {
                    let [r, g, b] = rgb.map(linear);
                    Ok(opaque([
                        gamma(1.2249 * r - 0.2247 * g),
                        gamma(-0.0420 * r + 1.0419 * g),
                        gamma(-0.0197 * r - 0.0786 * g + 1.0979 * b),
                    ]))
                }
                other => Err(format!(
                    "color({other} …) is not supported; use srgb, srgb-linear or display-p3"
                )),
            }
        }
        other => Err(format!("{other}() is not a colour; {HINT}")),
    }
}

fn single(tokens: &[Token]) -> Result<&Token, String> {
    match tokens {
        [token] => Ok(token),
        _ => Err(format!("a colour is one value; {HINT}")),
    }
}

fn mix(args: &[Token], context: &Context) -> Result<Rgba, String> {
    let parts = split(args, &Token::Comma);
    let [space, first, second] = parts.as_slice() else {
        return Err("color-mix() is color-mix(in oklab, <colour> 30%, <colour>)".into());
    };
    let space = match words(space).as_slice() {
        [Token::Ident(word), Token::Ident(space), ..] if word == "in" => space.clone(),
        _ => return Err("color-mix() starts with 'in srgb', 'in oklab' or 'in oklch'".into()),
    };
    let side = |tokens: &[Token]| -> Result<(Rgba, Option<f64>), String> {
        let (mut colour, mut share) = (None, None);
        for word in words(tokens) {
            match word {
                Token::Percent(percent) => share = Some(percent / 100.0),
                word => colour = Some(parse(word, context)?),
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
    let mixed = blend(&space, a, b, second / sum)?;
    Ok([mixed[0], mixed[1], mixed[2], mixed[3] * sum.min(1.0)])
}
