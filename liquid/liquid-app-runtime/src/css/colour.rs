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

pub fn blend(space: &str, a: Rgba, b: Rgba, share: f64) -> Result<Rgba, String> {
    let to = |colour: Rgba| -> Result<[f64; 3], String> {
        let rgb = [colour[0], colour[1], colour[2]];
        Ok(match space {
            "srgb" => rgb,
            "srgb-linear" => rgb.map(linear),
            "oklab" | "lab" => to_oklab(rgb),
            "oklch" | "lch" | "hsl" => {
                let [l, x, y] = to_oklab(rgb);
                [l, x.hypot(y), y.atan2(x)]
            }
            other => {
                return Err(format!(
                    "colours cannot be mixed in {other}; use srgb, oklab or oklch"
                ));
            }
        })
    };
    let (mut from, mut into) = (to(a)?, to(b)?);
    let polar = matches!(space, "oklch" | "lch" | "hsl");
    if polar {
        if from[1] < 1e-4 {
            from[2] = into[2];
        }
        if into[1] < 1e-4 {
            into[2] = from[2];
        }
        let turn = std::f64::consts::TAU;
        let apart = (into[2] - from[2] + turn * 1.5).rem_euclid(turn) - turn / 2.0;
        into[2] = from[2] + apart;
    }
    let alpha = a[3] + (b[3] - a[3]) * share;
    let mut mixed = [0.0; 3];
    for index in 0..3 {
        mixed[index] = if (polar && index == 2) || alpha == 0.0 {
            from[index] + (into[index] - from[index]) * share
        } else {
            (from[index] * a[3] * (1.0 - share) + into[index] * b[3] * share) / alpha
        };
    }
    let rgb = match space {
        "srgb" => mixed,
        "srgb-linear" => mixed.map(gamma),
        _ if polar => from_oklab([
            mixed[0],
            mixed[1] * mixed[2].cos(),
            mixed[1] * mixed[2].sin(),
        ]),
        _ => from_oklab(mixed),
    };
    Ok([rgb[0], rgb[1], rgb[2], alpha])
}

fn from_hsl(hue: f64, saturation: f64, lightness: f64) -> [f64; 3] {
    let reach = saturation * lightness.min(1.0 - lightness);
    [0.0, 8.0, 4.0].map(|offset| {
        let k = (offset + hue / 30.0).rem_euclid(12.0);
        lightness - reach * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

fn gamma(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

fn linear(value: f64) -> f64 {
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn from_oklab([l, a, b]: [f64; 3]) -> [f64; 3] {
    let cube = |value: f64| value * value * value;
    let long = cube(l + 0.396_337_777_4 * a + 0.215_803_757_3 * b);
    let middle = cube(l - 0.105_561_345_8 * a - 0.063_854_172_8 * b);
    let short = cube(l - 0.089_484_177_5 * a - 1.291_485_548_0 * b);
    [
        gamma(4.076_741_662_1 * long - 3.307_711_591_3 * middle + 0.230_969_929_2 * short),
        gamma(-1.268_438_004_6 * long + 2.609_757_401_1 * middle - 0.341_319_396_5 * short),
        gamma(-0.004_196_086_3 * long - 0.703_418_614_7 * middle + 1.707_614_701_0 * short),
    ]
}

fn to_oklab(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(linear);
    let long = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_994_5 * b).cbrt();
    let middle = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let short = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    [
        0.210_454_255_3 * long + 0.793_617_785_0 * middle - 0.004_072_046_8 * short,
        1.977_998_495_1 * long - 2.428_592_205_0 * middle + 0.450_593_709_9 * short,
        0.025_904_037_1 * long + 0.782_771_766_2 * middle - 0.808_675_766_0 * short,
    ]
}

fn from_lab([l, a, b]: [f64; 3]) -> [f64; 3] {
    let fy = (l + 16.0) / 116.0;
    let axis = |f: f64| {
        if f * f * f > 216.0 / 24_389.0 {
            f * f * f
        } else {
            (116.0 * f - 16.0) * 27.0 / 24_389.0
        }
    };
    let (x, y, z) = (
        axis(fy + a / 500.0) * 0.964_22,
        axis(fy),
        axis(fy - b / 200.0) * 0.825_21,
    );
    [
        gamma(3.133_856_1 * x - 1.616_866_7 * y - 0.490_614_6 * z),
        gamma(-0.978_768_4 * x + 1.916_141_5 * y + 0.033_454_0 * z),
        gamma(0.071_945_3 * x - 0.228_991_4 * y + 1.405_242_7 * z),
    ]
}
