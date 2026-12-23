use super::arrangement::four;
use super::background::{image, is_image};
use super::{Outcome, Props, expression, is};
use crate::css::tokens::{Token, words};
use crate::css::value::{Context, Quantity, evaluate};
use serde_json::{Value as Json, json};

pub const PARTS: [&str; 5] = [
    "border-image-source",
    "border-image-slice",
    "border-image-width",
    "border-image-outset",
    "border-image-repeat",
];
const WAYS: [&str; 4] = ["stretch", "repeat", "round", "space"];

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let json = match name {
        "border-image" => return whole(value, context, out),
        "border-image-source" => source(value, context)?,
        "border-image-slice" => slice(value, context)?,
        "border-image-width" => sides(value, true, context)?,
        "border-image-outset" => sides(value, false, context)?,
        _ => ways(value)?,
    };
    out.push((name, json));
    Ok(())
}

fn whole(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let mut found = json!([]);
    let mut repeat = Vec::new();
    let mut parts: [Vec<Token>; 3] = Default::default();
    let mut at = 0;
    for word in words(value) {
        let alone = std::slice::from_ref(word);
        match word {
            Token::Delim('/') if at < 2 => at += 1,
            Token::Url(_) => found = source(alone, context)?,
            Token::Function(name, _) if is_image(name) => found = source(alone, context)?,
            Token::Ident(none) if none == "none" => {}
            Token::Ident(way) if WAYS.contains(&way.as_str()) => repeat.push(word.clone()),
            _ => {
                parts[at].extend([Token::Space, word.clone()]);
            }
        }
    }
    let [cut, width, outset] = &parts;
    let given = |value: &[Token], usual: Json, read: &dyn Fn(&[Token]) -> Outcome<Json>| {
        if value.is_empty() {
            Ok(usual)
        } else {
            read(value)
        }
    };
    let spaced: Vec<Token> = repeat
        .into_iter()
        .flat_map(|way| [way, Token::Space])
        .collect();
    let usual = json!([[0, 100], [0, 100], [0, 100], [0, 100], false]);
    out.extend([
        ("border-image-source", found),
        (
            "border-image-slice",
            given(cut, usual, &|value| slice(value, context))?,
        ),
        (
            "border-image-width",
            given(width, json!([[1], [1], [1], [1]]), &|value| {
                sides(value, true, context)
            })?,
        ),
        (
            "border-image-outset",
            given(outset, json!([0, 0, 0, 0]), &|value| {
                sides(value, false, context)
            })?,
        ),
        (
            "border-image-repeat",
            given(&spaced, json!(["stretch", "stretch"]), &ways)?,
        ),
    ]);
    Ok(())
}

fn source(value: &[Token], context: &Context) -> Outcome<Json> {
    match image(value, context)? {
        Json::Null => Ok(json!([])),
        found => Ok(json!([found])),
    }
}

fn slice(value: &[Token], context: &Context) -> Outcome<Json> {
    let fills = |token: &&Token| is(std::slice::from_ref(*token), "fill");
    let parts = words(value);
    let kept: Vec<Token> = (parts.iter().filter(|token| !fills(token)))
        .flat_map(|token| [Token::Space, (*token).clone()])
        .collect();
    let part = |part: Vec<Token>| match evaluate(&part, context)? {
        Quantity::Number(number) if number >= 0.0 => Ok(json!([number * context.zoom, 0])),
        Quantity::Percent(share) if share >= 0.0 => Ok(json!([0, share])),
        _ => Err("a slice is a number without a unit or a percentage".to_owned()),
    };
    let mut cut = four(&kept)?
        .into_iter()
        .map(part)
        .collect::<Outcome<Vec<_>>>()?;
    cut.push(json!(parts.iter().any(fills)));
    Ok(json!(cut))
}

fn sides(value: &[Token], wide: bool, context: &Context) -> Outcome<Json> {
    let part = |part: Vec<Token>| {
        if wide && is(&part, "auto") {
            return Ok(json!("auto"));
        }
        if let Ok(Quantity::Number(times)) = evaluate(&part, context) {
            return match times >= 0.0 {
                true => Ok(json!([times])),
                false => Err("it cannot be negative".to_owned()),
            };
        }
        let expr = expression(&part, wide, context)?;
        match expr.plain().is_some_and(|px| px < 0.0) {
            true => Err("it cannot be negative".to_owned()),
            false => Ok(expr.json()),
        }
    };
    let parts = four(value)?
        .into_iter()
        .map(part)
        .collect::<Outcome<Vec<_>>>()?;
    Ok(json!(parts))
}

fn ways(value: &[Token]) -> Outcome<Json> {
    let parts: Vec<String> = words(value).into_iter().map(Token::to_string).collect();
    let known = |way: &String| WAYS.contains(&way.as_str());
    match parts.as_slice() {
        [both] if known(both) => Ok(json!([both, both])),
        [across, down] if known(across) && known(down) => Ok(json!([across, down])),
        _ => Err("use stretch, repeat, round or space".into()),
    }
}
