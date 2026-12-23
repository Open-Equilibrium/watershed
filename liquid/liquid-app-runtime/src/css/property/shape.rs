use super::names::{NEGATIVE, PERCENT};
use super::{
    MISSING, Outcome, Props, apart, at_most, expression, is, length, longhands, misplaced,
};
use crate::css::tokens::{Token, trimmed, words};
use crate::css::value::{Context, Quantity, evaluate};
use serde_json::{Value as Json, json};

const STACKS: &str = "opacity transform translate rotate scale filter backdrop-filter clip-path mask mask-image mix-blend-mode isolation perspective position z-index contain view-transition-name";
const HOLDS: &str = "transform translate rotate scale filter backdrop-filter perspective contain";

fn list(value: &[Token], allowed: &str) -> Outcome<Vec<String>> {
    let given = words(value);
    apart(&given)?;
    let given: Vec<String> = given.iter().map(ToString::to_string).collect();
    match given
        .iter()
        .all(|word| allowed.split(' ').any(|known| known == word))
    {
        true => Ok(given),
        false => Err(format!("use {}", allowed.replace(' ', ", "))),
    }
}

fn names(value: &[Token]) -> Outcome<Json> {
    let mut names = Vec::new();
    for word in words(value) {
        match word {
            Token::Ident(none) if none == "none" => match value {
                [_] => {}
                _ => return Err(misplaced(std::slice::from_ref(word))),
            },
            Token::Ident(name) => names.push(name.clone()),
            _ => return Err("it takes names".into()),
        }
    }
    Ok(json!(names))
}

fn will_change(value: &[Token]) -> Json {
    let print = |token: &Token| token.to_string();
    let names: Vec<String> = words(value).into_iter().map(print).collect();
    let among = |known: &str| {
        names.iter().any(|name| {
            let longer = longhands(name).unwrap_or_default();
            let is_known = |name: &str| known.split(' ').any(|known| known == name);
            is_known(name) || longer.into_iter().any(is_known)
        })
    };
    json!([among(STACKS), among(HOLDS)])
}

fn container(value: &[Token]) -> Outcome<Vec<String>> {
    if value.is_empty() {
        return Err(MISSING.into());
    }
    if value.contains(&Token::Delim('/')) {
        return Err(misplaced(value));
    }
    let kinds = list(value, "normal size inline-size scroll-state")?;
    let sizes = kinds.iter().filter(|kind| kind.ends_with("size"));
    match sizes.count() {
        0 | 1 => Ok(kinds),
        _ => Err(misplaced(value)),
    }
}

fn contain(value: &[Token]) -> Outcome<Json> {
    let mut found = list(
        value,
        "none strict content size inline-size layout style paint",
    )?;
    let whole = |name: &str| found.iter().any(|word| word == name);
    if found.len() > 1 && (whole("strict") || whole("content")) {
        return Err(misplaced(value));
    }
    if whole("strict") {
        found = ["size", "layout", "paint"].map(str::to_owned).to_vec();
    } else if whole("content") {
        found = ["layout", "paint"].map(str::to_owned).to_vec();
    }
    found.retain(|word| word != "none" && word != "style");
    Ok(json!(found))
}

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let json = match name {
        "container" => {
            let at = value.iter().position(|token| *token == Token::Delim('/'));
            let (first, kind) = value.split_at(at.unwrap_or(value.len()));
            out.push(("container-name", names(trimmed(first))?));
            out.push((
                "container-type",
                json!(match kind.get(1..) {
                    None => Vec::new(),
                    Some(kind) => container(trimmed(kind))?,
                }),
            ));
            return Ok(());
        }
        "container-name" => names(value)?,
        "container-type" => json!(container(value)?),
        "will-change" => will_change(value),
        "contain" => contain(value)?,
        "content-visibility" => match value {
            [Token::Ident(word)] if word == "visible" || word == "auto" => json!(word),
            _ => return Err("use display: none or visibility: hidden".into()),
        },
        "contain-intrinsic-size" => {
            let parts: Vec<Token> = words(value).into_iter().cloned().collect();
            let auto = |at: usize| usize::from(parts.get(at).is_some_and(is_auto));
            let (wide, tall) = parts.split_at(parts.len().min(1 + auto(0)));
            let tall = match tall {
                [] => wide,
                [lone] if is_auto(lone) => wide,
                tall => tall,
            };
            out.push(("contain-intrinsic-width", intrinsic(wide, context)?));
            out.push(("contain-intrinsic-height", intrinsic(tall, context)?));
            return Ok(());
        }
        "contain-intrinsic-width" | "contain-intrinsic-height" => intrinsic(value, context)?,
        "zoom" => match evaluate_zoom(value, context)? {
            zoom if (0.0..=100.0).contains(&zoom) => json!(if zoom == 0.0 { 1.0 } else { zoom }),
            _ => return Err("use a number from 0.1 to 100".into()),
        },
        "tab-size" => match evaluate(value, context)? {
            Quantity::Number(count) if count >= 0.0 => json!([count.min(1000.0), 0]),
            _ => json!([0, expression(value, false, context)?.of(0.0).max(0.0)]),
        },
        "clip" => clip(value, context)?,
        "rx" | "ry" | "r" | "x" | "y" | "cx" | "cy" => {
            let flags = if name.starts_with(['c', 'x', 'y']) {
                PERCENT | NEGATIVE
            } else {
                PERCENT
            };
            match evaluate(value, context) {
                Ok(Quantity::Number(number)) => json!(number),
                _ => length(
                    value,
                    flags,
                    if name.starts_with('r') && name.len() == 2 {
                        "auto"
                    } else {
                        ""
                    },
                    context,
                )?,
            }
        }
        "d" => match value {
            [Token::Ident(none)] if none == "none" => Json::Null,
            [Token::Function(path, inner)] if path == "path" => match words(inner).as_slice() {
                [Token::Text(path)] => json!(path),
                _ => return Err("path() takes a quoted SVG path".into()),
            },
            _ => return Err("use path(\"…\")".into()),
        },
        _ => {
            let order = list(value, "normal fill stroke markers")?;
            let mut order: Vec<&str> = order.iter().map(String::as_str).collect();
            order.retain(|word| *word != "normal");
            for word in ["fill", "stroke", "markers"] {
                if !order.contains(&word) {
                    order.push(word);
                }
            }
            json!(order)
        }
    };
    out.push((name, json));
    Ok(())
}

fn evaluate_zoom(value: &[Token], context: &Context) -> Outcome<f64> {
    match value {
        [Token::Ident(word)] if word == "normal" || word == "reset" => Ok(1.0),
        value => match evaluate(value, context)? {
            Quantity::Number(number) => Ok(number),
            Quantity::Percent(share) => Ok(share / 100.0),
            _ => Err("use a number such as 1.5 or a percentage".into()),
        },
    }
}

fn is_auto(token: &Token) -> bool {
    matches!(token, Token::Ident(word) if word == "auto")
}

fn intrinsic(value: &[Token], context: &Context) -> Outcome<Json> {
    let value = match value {
        [auto, rest @ ..] if is_auto(auto) => rest,
        value => value,
    };
    if value.is_empty() {
        return Ok(json!(0));
    }
    let is_wrong = |token: &&Token| is_auto(token) || matches!(token, Token::Percent(_));
    if let Some(auto) = value.iter().find(is_wrong) {
        return Err(misplaced(std::slice::from_ref(auto)));
    }
    at_most(value, 1)?;
    let parts: Vec<Token> = words(value).into_iter().cloned().collect();
    match is(&parts, "none") {
        true => Ok(json!(0)),
        false => length(&parts, 0, "", context),
    }
}

fn clip(value: &[Token], context: &Context) -> Outcome<Json> {
    match value {
        [Token::Ident(auto)] if auto == "auto" => Ok(Json::Null),
        [Token::Function(rect, args)] if rect == "rect" => {
            let edges = words(args)
                .into_iter()
                .filter(|word| **word != Token::Comma);
            let edges = edges.map(|edge| match edge {
                Token::Ident(auto) if auto == "auto" => Ok(Json::Null),
                edge => Ok(expression(std::slice::from_ref(edge), false, context)?.json()),
            });
            let edges = edges.collect::<Outcome<Vec<Json>>>()?;
            match edges.len() {
                4 => Ok(json!(edges)),
                _ => Err("rect() takes top, right, bottom and left".into()),
            }
        }
        _ => Err("use rect(top, right, bottom, left) or clip-path: inset()".into()),
    }
}
