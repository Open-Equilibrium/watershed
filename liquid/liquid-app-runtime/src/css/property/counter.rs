use super::{Outcome, Props, bounded, misplaced};
use crate::css::tokens::{Token, split, trimmed, words};
use crate::css::value::{Context, Quantity, evaluate};
use serde_json::{Value as Json, json};

pub const STYLES: &str = "none disc circle square disclosure-open disclosure-closed decimal decimal-leading-zero lower-alpha lower-latin upper-alpha upper-latin lower-roman upper-roman lower-greek arabic-indic bengali cambodian devanagari gujarati gurmukhi kannada khmer lao malayalam mongolian myanmar oriya persian tamil telugu thai tibetan urdu";

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let json = match name {
        "content" => content(value)?,
        "quotes" => quotes(value)?,
        "counter-increment" => counts(value, 1.0, context)?,
        _ => counts(value, 0.0, context)?,
    };
    out.push((name, json));
    Ok(())
}

fn counts(value: &[Token], usual: f64, context: &Context) -> Outcome<Json> {
    let mut list: Vec<(String, f64)> = Vec::new();
    let mut open = false;
    for word in words(value) {
        match word {
            Token::Ident(none) if none == "none" => alone(word, value)?,
            Token::Ident(name) => {
                list.push((name.clone(), usual));
                open = true;
            }
            word => {
                if !list.is_empty() && !std::mem::take(&mut open) {
                    return Err(misplaced(std::slice::from_ref(word)));
                }
                let amount = evaluate(std::slice::from_ref(word), context);
                let (Ok(Quantity::Number(amount)), Some(last)) = (amount, list.last_mut()) else {
                    return Err("it takes names with whole numbers, for example item 1".into());
                };
                last.1 = amount.round();
            }
        }
    }
    let list = list.into_iter().map(|(name, amount)| json!([name, amount]));
    Ok(json!(bounded(list.collect())?))
}

fn alone(word: &Token, value: &[Token]) -> Outcome {
    match value.len() {
        1 => Ok(()),
        _ => Err(misplaced(std::slice::from_ref(word))),
    }
}

fn quotes(value: &[Token]) -> Outcome<Json> {
    let mut marks = Vec::new();
    for word in words(value) {
        match word {
            Token::Text(text) => marks.push(text.clone()),
            Token::Ident(auto) if auto == "auto" => {
                return alone(word, value).map(|()| json!("auto"));
            }
            Token::Ident(none) if none == "none" => {
                return alone(word, value).map(|()| json!([]));
            }
            _ => return Err("it takes pairs of quoted marks, for example \"«\" \"»\"".into()),
        }
    }
    match marks.len() % 2 {
        0 => Ok(json!(bounded(marks)?)),
        _ => Err("each opening mark needs a closing one".into()),
    }
}

fn counter(args: &[Token], nested: bool) -> Outcome<Json> {
    let parts = split(args, &Token::Comma);
    if let Some(part) = parts.get(if nested { 3 } else { 2 }) {
        return Err(misplaced(part));
    }
    let [Token::Ident(name)] = parts[0] else {
        return Err("counter() needs a name such as counter(item)".into());
    };
    let (between, style) = match (nested, parts.get(1)) {
        (true, Some([Token::Text(between)])) => (Some(between), parts.get(2)),
        (true, _) => return Err("counters() takes a name and a quoted separator".into()),
        (false, style) => (None, style),
    };
    let style = match style {
        None => "decimal".to_owned(),
        Some([Token::Ident(style)]) if STYLES.split(' ').any(|known| known == style) => {
            style.clone()
        }
        Some(_) => return Err(format!("a counter is one of {}", STYLES.replace(' ', ", "))),
    };
    Ok(json!({"count": name, "between": between, "style": style}))
}

fn content(value: &[Token]) -> Outcome<Json> {
    let mut parts = Vec::new();
    let halves = split(value, &Token::Delim('/'));
    if let Some(part) = halves.get(2) {
        return Err(misplaced(part));
    }
    for word in words(halves[0]) {
        parts.push(match word {
            Token::Text(text) => json!(text),
            Token::Ident(none) if none == "none" || none == "normal" => {
                return alone(word, value).map(|()| Json::Null);
            }
            Token::Ident(quote)
                if matches!(
                    quote.as_str(),
                    "open-quote" | "close-quote" | "no-open-quote" | "no-close-quote"
                ) =>
            {
                json!({"quote": quote})
            }
            Token::Url(_) => {
                return Err("a picture in content is not drawn; use content: \"\", display: inline-block, a size and a background-image".into());
            }
            Token::Function(name, args) if name == "counter" => counter(trimmed(args), false)?,
            Token::Function(name, args) if name == "counters" => counter(trimmed(args), true)?,
            _ => {
                return Err(
                    "it takes quoted text, attr(name), counter(name) or open-quote"
                        .into(),
                );
            }
        });
    }
    Ok(json!(bounded(parts)?))
}
