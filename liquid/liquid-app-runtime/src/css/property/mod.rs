mod arrangement;
mod background;
mod border;
mod effect;
mod gradient;
mod grid;
mod motion;
mod names;
mod position;
mod shorthand;
mod stroke;
mod text;
mod transform;

use super::colour;
use super::tokens::{Token, print, split, trimmed, words};
use super::value::{Context, Expr, Quantity, evaluate};
use crate::{MAX_CSS_LAYERS, MAX_CSS_LIST};
use names::{NEGATIVE, PERCENT, canonical};
use serde_json::{Value as Json, json};

pub use motion::ease;
pub use names::{INHERITED, unknown};
pub use shorthand::{is_shorthand, longhands};

pub type Props = Vec<(&'static str, Json)>;
type Outcome<T = ()> = Result<T, String>;

pub fn declare(name: &str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let value = trimmed(value);
    if value.is_empty() {
        return Err(format!("{name} has no value"));
    }
    let name = canonical(name);
    let found = declare_known(name, value, context, out);
    found.map_err(|message| match message.starts_with("the property") {
        true => message,
        false => format!("{name}: {} is not supported: {message}", print(value)),
    })
}

fn declare_known(name: &str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    if let ("list-style-type", [Token::Text(text)]) = (name, value) {
        out.push(("list-style-type", json!({"text": text})));
        return Ok(());
    }
    if let Some((name, allowed)) = names::KEYWORDS.iter().find(|(known, _)| *known == name) {
        out.push((name, json!(keywords(name, value, allowed)?)));
        return Ok(());
    }
    if let Some((name, flags, allowed)) = names::LENGTHS.iter().find(|(known, ..)| *known == name) {
        let json = match *name == "column-gap" && is(value, "normal") {
            true => json!("normal"),
            false => length(value, *flags, allowed, context)?,
        };
        out.push((name, json));
        return Ok(());
    }
    if let Some(name) = names::COLOURS.iter().find(|known| **known == name) {
        out.push((name, paint_colour(name, value, context)?));
        return Ok(());
    }
    if let Some((name, low, high)) = names::NUMBERS.iter().find(|(known, ..)| *known == name) {
        let auto = matches!(value, [Token::Ident(word)] if word == "auto" || word == "none");
        let json = match evaluate(value, context) {
            _ if auto && matches!(*name, "z-index" | "line-clamp" | "column-count") => {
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
        "border" | "outline" => border::declare,
        "column" | "columns" => border::declare,
        "background" | "mask" => background::declare,
        "transition" | "animation" => motion::declare,
        "font" | "line" | "list" | "content" | "vertical" => text::declare,
        "text" if *name == "text-decoration" => text::declare,
        "stroke" | "marker" => stroke::declare,
        "box" | "text" | "filter" | "backdrop" | "clip" => effect::declare,
        "transform" | "perspective" | "object" | "translate" | "rotate" | "scale" => {
            transform::declare
        }
        _ => arrangement::declare,
    };
    declare(name, value, context, out)
}

fn keywords(name: &str, value: &[Token], allowed: &str) -> Outcome<String> {
    let given = print(value).to_ascii_lowercase();
    let several = matches!(
        name,
        "text-decoration-line" | "grid-auto-flow" | "font-variant-numeric"
    );
    let given = match given.strip_prefix("safe ").or(given.strip_prefix("first ")) {
        Some(rest) if name.contains("align") || name.contains("justify") => rest.to_owned(),
        _ => given,
    };
    let fits = |word: &str| allowed.split(' ').any(|known| known == word);
    let fine = if several {
        given.split(' ').all(fits)
    } else {
        fits(&given)
    };
    if fine {
        return Ok(given);
    }
    let hint = match (name, given.as_str()) {
        ("text-align", "-webkit-center") => "; use center",
        _ => "",
    };
    Err(format!("use one of {}{hint}", allowed.replace(' ', ", ")))
}

fn length(value: &[Token], flags: u8, allowed: &str, context: &Context) -> Outcome<Json> {
    if let [Token::Ident(word)] = value {
        return match word.as_str() {
            "thin" if allowed.contains("thin") => Ok(json!(1)),
            "medium" if allowed.contains("thin") => Ok(json!(3)),
            "thick" if allowed.contains("thin") => Ok(json!(5)),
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
    if flags & NEGATIVE == 0 && expr.plain().is_some_and(|px| px < 0.0) {
        return Err("it cannot be negative".into());
    }
    Ok(expr.json())
}

pub fn expression(value: &[Token], percent: bool, context: &Context) -> Outcome<Expr> {
    let quantity = evaluate(value, context)?;
    if !percent && matches!(quantity, Quantity::Percent(_)) {
        return Err("percentages do not work here; use px, em or rem".into());
    }
    match quantity {
        Quantity::Number(number) if number != 0.0 => {
            Err(format!("{number} needs a unit, for example {number}px"))
        }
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
        _ => Err("a time needs a unit, for example 0.3s or 300ms".into()),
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
        _ => Err("an angle needs a unit, for example 45deg".into()),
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
