mod aliases;
mod arrangement;
mod background;
mod border;
mod border_image;
mod counter;
mod effect;
mod gradient;
mod grid;
mod idle;
mod invalid;
mod motion;
mod names;
mod position;
mod scroll;
mod shape;
mod shorthand;
mod stroke;
mod text;
mod transform;

use super::colour;
use super::tokens::{Token, print, split, trimmed, words};
use super::value::{Context, Expr, Quantity, UNWRITTEN, evaluate, unbounded};
use crate::{MAX_CSS_LAYERS, MAX_CSS_LIST};
use aliases::canonical;
use idle::{is_ignored, only};
use names::{NEGATIVE, PERCENT};
use serde_json::{Value as Json, json};

pub use aliases::{is_flow, is_inline_flow, mirrored, standing};
pub use counter::STYLES;
pub use invalid::is_invalid;
pub use motion::ease;
pub use names::{INHERITED, unknown};
pub use shorthand::{is_shorthand, longhands};

pub type Props = Vec<(&'static str, Json)>;
type Outcome<T = ()> = Result<T, String>;

const MISPLACED: &str = "does not belong there";
const MISSING: &str = "needs more values";

fn misplaced(what: &[Token]) -> String {
    format!("{} {MISPLACED}", print(what))
}

fn once<T>(slot: &mut Option<T>, value: T, word: &[Token]) -> Outcome {
    match slot.replace(value) {
        Some(_) => Err(misplaced(word)),
        None => Ok(()),
    }
}

fn at_most(value: &[Token], most: usize) -> Outcome {
    match words(value).get(most) {
        Some(word) => Err(misplaced(std::slice::from_ref(*word))),
        None => Ok(()),
    }
}

fn arguments(args: &[Token], most: usize) -> Outcome<Vec<&[Token]>> {
    let parts: Vec<&[Token]> = split(args, &Token::Comma);
    for part in parts.iter().take(most) {
        at_most(part, 1)?;
    }
    match parts.get(most) {
        Some(part) => Err(misplaced(part)),
        None => Ok(parts),
    }
}

pub fn declare(name: &str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let value = trimmed(value);
    if value.is_empty() {
        return Err(format!("{name} has no value"));
    }
    if let Some(axis) = name.strip_prefix("mask-position-") {
        return Err(format!(
            "the property {name} is not supported; use mask-position or -webkit-mask-position-{axis}"
        ));
    }
    let value = &broken(name, value);
    let name = canonical(name);
    if is_ignored(name) {
        return Ok(());
    }
    if let Some((words, hint)) = only(name) {
        let given = print(value).to_ascii_lowercase();
        return match words.split(' ').any(|word| word == given) {
            true => Ok(()),
            false => Err(format!("{name}: {given} is not supported; {hint}")),
        };
    }
    let found = declare_known(name, value, context, out);
    found.map_err(|message| match message.starts_with("the property") {
        true => message,
        false => format!("{name}: {} is not supported: {message}", print(value)),
    })
}

fn broken(name: &str, value: &[Token]) -> Vec<Token> {
    let word = match name {
        _ if !is(value, "always") => return value.to_vec(),
        "page-break-before" | "page-break-after" => "page",
        "-webkit-column-break-before" | "-webkit-column-break-after" => "column",
        _ => return value.to_vec(),
    };
    vec![Token::Ident(word.to_owned())]
}

fn declare_known(name: &str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    if let ("list-style-type", [Token::Text(text)]) = (name, value) {
        out.push(("list-style-type", json!({"text": text})));
        return Ok(());
    }
    if let Some((name, allowed)) = names::KEYWORDS.iter().find(|(known, _)| *known == name) {
        let given = keywords(name, value, allowed)?;
        let as_named = *name == "appearance" && given != "none";
        let given = if as_named { "auto" } else { &given };
        out.push((name, json!(given)));
        return Ok(());
    }
    if let Some((name, flags, allowed)) = names::LENGTHS.iter().find(|(known, ..)| *known == name) {
        let mut json = match *name == "column-gap" && is(value, "normal") {
            true => json!("normal"),
            false => length(value, *flags, allowed, context)?,
        };
        if name.starts_with("border-")
            || name.starts_with("outline-w")
            || *name == "column-rule-width"
        {
            json = whole_dots(json);
        }
        out.push((name, json));
        return Ok(());
    }
    if let Some(name) = names::COLOURS.iter().find(|known| **known == name) {
        out.push((name, paint_colour(name, value, context)?));
        return Ok(());
    }
    if let Some((name, low, high)) = names::NUMBERS.iter().find(|(known, ..)| *known == name) {
        let auto = matches!(value, [Token::Ident(word)] if word == "auto" || word == "none");
        let json = match unbounded(value, context) {
            _ if auto
                && (matches!(*name, "z-index" | "column-count")
                    || name.ends_with("line-clamp")) =>
            {
                json!("auto")
            }
            Ok(Quantity::Number(number)) => json!(number.clamp(*low, *high)),
            Ok(Quantity::Percent(share)) => json!((share / 100.0).clamp(*low, *high)),
            Ok(_) => return Err("it takes a plain number".into()),
            Err(error) => return Err(error),
        };
        out.push((name, json));
        return Ok(());
    }
    let Some(name) = names::OTHERS.iter().find(|known| **known == name) else {
        return Err(unknown(name));
    };
    let family = name.split_once('-').map_or(*name, |(family, _)| family);
    let declare = match family {
        "grid" => grid::declare,
        "border" if name.starts_with("border-image") => border_image::declare,
        "border" | "outline" => border::declare,
        "column" | "columns" => border::declare,
        "background" | "mask" => background::declare,
        "transition" | "animation" => motion::declare,
        "scrollbar" => scrollbar,
        "scroll" => scroll::declare,
        "content" if *name != "content" => shape::declare,
        "content" | "counter" | "quotes" => counter::declare,
        "font" | "line" | "list" | "vertical" | "white" => text::declare,
        "text" if matches!(*name, "text-decoration" | "text-wrap") => text::declare,
        "stroke" | "marker" => stroke::declare,
        "" => text::stroke,
        "clip" if *name == "clip" => shape::declare,
        "box" | "text" | "filter" | "backdrop" | "clip" => effect::declare,
        "transform" | "perspective" | "object" | "translate" | "rotate" | "scale" => {
            transform::declare
        }
        "container" | "will" | "contain" | "zoom" | "tab" | "rx" | "ry" | "r" | "x" | "y"
        | "cx" | "cy" | "d" | "paint" => shape::declare,
        _ => arrangement::declare,
    };
    declare(name, value, context, out)
}

fn scrollbar(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let parts = words(value);
    let json = match parts.as_slice() {
        [Token::Ident(auto)] if auto == "auto" => json!([]),
        [thumb, track] => {
            let read = |token: &Token| colour::parse(token, context).map(colour::hex);
            json!([read(thumb)?, read(track)?])
        }
        _ => return Err("use auto or two colours, for the thumb and the track".into()),
    };
    out.push((name, json));
    Ok(())
}

const SIDED: &str = "start end self-start self-end flex-start flex-end left right center";
const RIVALS: &[&str] = &[
    "row column",
    "lining-nums oldstyle-nums",
    "proportional-nums tabular-nums",
    "diagonal-fractions stacked-fractions",
    "common-ligatures no-common-ligatures",
    "discretionary-ligatures no-discretionary-ligatures",
    "historical-ligatures no-historical-ligatures",
    "contextual no-contextual",
    "full-width proportional-width",
];

fn apart(list: &[&Token]) -> Outcome {
    let is_alone =
        |token: &Token| matches!(token, Token::Ident(word) if word == "none" || word == "normal");
    let is_among = |token: &Token, group: &str| matches!(token, Token::Ident(word) if group.split(' ').any(|known| known == word));
    let rivals = |one: &Token, two: &Token| {
        let both = |group: &&str| is_among(one, group) && is_among(two, group);
        one == two || is_alone(one) || is_alone(two) || RIVALS.iter().any(both)
    };
    for (index, word) in list.iter().enumerate() {
        if list[..index].iter().any(|before| rivals(before, word)) {
            return Err(misplaced(std::slice::from_ref(*word)));
        }
    }
    Ok(())
}

fn keywords(name: &str, value: &[Token], allowed: &str) -> Outcome<String> {
    let given = print(value).to_ascii_lowercase();
    let several = matches!(
        name,
        "text-decoration-line"
            | "grid-auto-flow"
            | "font-variant-numeric"
            | "font-variant-ligatures"
            | "font-variant-east-asian"
            | "color-scheme"
    );
    let aligned = name.starts_with("align") || name.starts_with("justify");
    let fits = |word: &str| allowed.split(' ').any(|known| known == word);
    let given = match given.split_once(' ') {
        Some(("first", "baseline")) if aligned && fits("baseline") => "baseline".to_owned(),
        Some(("legacy", side) | (side, "legacy"))
            if name == "justify-items" && matches!(side, "left" | "right" | "center") =>
        {
            given
        }
        None if aligned && matches!(given.as_str(), "safe" | "unsafe") => {
            return Err(MISSING.into());
        }
        Some(("safe" | "unsafe", side)) if aligned && fits(side) => {
            return match SIDED.split(' ').any(|known| known == side) {
                true => Ok(given),
                false => Err(misplaced(value)),
            };
        }
        Some((first, _)) if aligned && !matches!(first, "safe" | "unsafe" | "first" | "last") => {
            return Err(misplaced(value));
        }
        _ => given,
    };
    if several {
        apart(&words(value))?;
    } else if !matches!(name, "display" | "text-align") {
        at_most(value, if aligned { 2 } else { 1 })?;
    }
    let fine = if several {
        given.split(' ').all(fits)
    } else {
        fits(&given)
    };
    if fine {
        return Ok(given);
    }
    Err(format!("use one of {}", allowed.replace(' ', ", ")))
}

fn length(value: &[Token], flags: u8, allowed: &str, context: &Context) -> Outcome<Json> {
    if let [Token::Ident(word)] = value {
        return match word.as_str() {
            "thin" if allowed.contains("thin") => Ok(json!(context.zoom)),
            "medium" if allowed.contains("thin") => Ok(json!(3.0 * context.zoom)),
            "thick" if allowed.contains("thin") => Ok(json!(5.0 * context.zoom)),
            "normal" if allowed.contains("normal") => Ok(json!(0)),
            word if allowed.split(' ').any(|known| known == word) => Ok(json!(word)),
            _ => Err(format!(
                "use a length{}{}",
                if allowed.is_empty() {
                    ""
                } else {
                    " or one of "
                },
                allowed.replace(' ', ", ")
            )),
        };
    }
    let expr = expression(value, flags & PERCENT != 0, context)?;
    let below = |expr: &Expr| expr.plain().is_some_and(|px| px < 0.0);
    if flags & NEGATIVE == 0 && below(&expr) {
        if !matches!(value, [Token::Function(..)]) {
            return Err("it cannot be negative".into());
        }
        return Ok(json!(0));
    }
    let whole = expr.plain().is_some() && shares(value);
    Ok(if whole {
        json!([expr.json(), 0])
    } else {
        expr.json()
    })
}

fn whole_dots(width: Json) -> Json {
    match width.as_f64() {
        Some(px) if px > 0.0 => json!(px.floor().max(1.0)),
        _ => width,
    }
}

fn shares(value: &[Token]) -> bool {
    value.iter().any(|token| match token {
        Token::Percent(_) => true,
        Token::Function(_, inner) | Token::Group(_, inner) => shares(inner),
        _ => false,
    })
}

pub fn expression(value: &[Token], percent: bool, context: &Context) -> Outcome<Expr> {
    let quantity = evaluate(value, context)?;
    if !percent && matches!(quantity, Quantity::Percent(_)) {
        return Err("percentages do not work here; use px, em or rem".into());
    }
    match quantity {
        Quantity::Number(number) if number != 0.0 => Err(format!(
            "{number} without a unit, as in {number}px, {UNWRITTEN}"
        )),
        quantity => quantity.expr().ok_or_else(|| "a length is needed".into()),
    }
}

pub fn px(value: &[Token], context: &Context) -> Outcome<f64> {
    let expr = expression(value, false, context)?;
    expr.plain()
        .ok_or_else(|| "a plain length such as 12px is needed".into())
}

pub fn time(value: &[Token], context: &Context) -> Outcome<f64> {
    match evaluate(value, context)? {
        Quantity::Time(seconds) => Ok(seconds.clamp(-3600.0, 86_400.0)),
        Quantity::Number(0.0) => Ok(0.0),
        _ => Err(format!("a time without a unit, as in 0.3s, {UNWRITTEN}")),
    }
}

fn paint_colour(name: &str, value: &[Token], context: &Context) -> Outcome<Json> {
    if matches!(name, "fill" | "stroke") {
        match value {
            [Token::Ident(word)]
                if matches!(word.as_str(), "none" | "context-fill" | "context-stroke") =>
            {
                return Ok(json!(word));
            }
            [Token::Url(url)] => {
                return reference(url, "a gradient or <pattern>, for example url(#sky)");
            }
            _ => {}
        }
    }
    if matches!(value, [Token::Ident(auto)] if auto == "auto" && matches!(name, "caret-color" | "accent-color"))
    {
        return Ok(json!("auto"));
    }
    let [token] = value else {
        return Err("it takes one colour".into());
    };
    Ok(json!(colour::hex(colour::parse(token, context)?)))
}

fn reference(url: &str, what: &str) -> Outcome<Json> {
    let id = url.strip_prefix('#');
    let id = id.ok_or_else(|| format!("url() here names {what}"))?;
    Ok(json!({"id": id}))
}

fn angle(value: &[Token], context: &Context) -> Outcome<f64> {
    match evaluate(value, context)? {
        Quantity::Angle(degrees) => Ok(degrees),
        Quantity::Number(0.0) => Ok(0.0),
        _ => Err(format!("an angle without a unit, as in 45deg, {UNWRITTEN}")),
    }
}

fn layers<T>(value: &[Token], read: impl FnMut(&[Token]) -> Outcome<T>) -> Outcome<Vec<T>> {
    let parts = split(value, &Token::Comma);
    if parts.len() > MAX_CSS_LAYERS {
        return Err(format!("it has more than {MAX_CSS_LAYERS} layers"));
    }
    parts.into_iter().map(read).collect()
}

fn is(value: &[Token], word: &str) -> bool {
    matches!(value, [Token::Ident(found)] if found.eq_ignore_ascii_case(word))
}

fn choice(value: &[Token], allowed: &str) -> Outcome<Json> {
    let given = print(value);
    match allowed.split(' ').any(|known| known == given) {
        true => Ok(json!(given)),
        false => Err(format!("use one of {}", allowed.replace(' ', ", "))),
    }
}

fn bounded<T>(list: Vec<T>) -> Outcome<Vec<T>> {
    match list.len() > MAX_CSS_LIST {
        true => Err(format!("a list has at most {MAX_CSS_LIST} entries")),
        false => Ok(list),
    }
}

fn lengths(value: &[Token], context: &Context) -> Outcome<Vec<Json>> {
    let parts = words(value)
        .into_iter()
        .filter(|word| **word != Token::Comma);
    parts
        .map(|word| Ok(expression(std::slice::from_ref(word), true, context)?.json()))
        .collect()
}

fn numbers(value: &[Token], context: &Context) -> Outcome<Vec<f64>> {
    let parts = words(value)
        .into_iter()
        .filter(|word| **word != Token::Comma);
    parts
        .map(
            |word| match evaluate(std::slice::from_ref(word), context)? {
                Quantity::Number(number) => Ok(number),
                Quantity::Percent(share) => Ok(share / 100.0),
                _ => Err(format!("{word} is not a plain number")),
            },
        )
        .collect()
}
