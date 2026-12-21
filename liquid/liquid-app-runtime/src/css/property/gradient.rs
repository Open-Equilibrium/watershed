use super::position::centre;
use super::{Outcome, angle, expression};
use crate::MAX_CSS_STOPS;
use crate::css::colour::{self, hex};
use crate::css::colour_space::blend;
use crate::css::tokens::{Token, split, words};
use crate::css::value::{Context, Quantity, evaluate};
use serde_json::{Value as Json, json};

pub fn gradient(name: &str, args: &[Token], context: &Context) -> Outcome<Json> {
    let kind = name
        .trim_start_matches("repeating-")
        .trim_start_matches("-webkit-")
        .trim_end_matches("-gradient");
    let mut parts = split(args, &Token::Comma);
    let first = words(parts.first().copied().unwrap_or(&[]));
    let coloured = |token: &&Token| colour::parse(token, context).is_ok();
    let (mut head, mut space) = (Vec::new(), "srgb");
    if !first.is_empty() && !first.first().is_some_and(coloured) {
        head = first;
        parts.remove(0);
    }
    if let Some(at) = named(&head, "in") {
        if let Some(Token::Ident(found)) = head.get(at + 1) {
            space = found;
        }
        head.drain(at..(at + 2).min(head.len()));
    }
    let middle = named(&head, "at").map_or_else(Vec::new, |at| head.split_off(at));
    let mut made = json!({"g": kind});
    if name.starts_with("repeating-") {
        made["r"] = json!(true);
    }
    if kind != "linear" {
        made["at"] = centre(middle.get(1..).unwrap_or_default(), context)?;
    }
    match kind {
        "linear" => match head.as_slice() {
            [] => made["a"] = json!(180),
            [to, sides @ ..] if is(to, "to") => made["to"] = direction(sides)?,
            [degrees] => made["a"] = json!(angle(std::slice::from_ref(*degrees), context)?),
            _ => return Err("linear-gradient() starts with an angle or to <side>".into()),
        },
        "radial" => {
            let (circle, size) = extent(&head, context)?;
            made["circle"] = json!(circle);
            made["size"] = size;
        }
        "conic" => {
            made["a"] = match head.as_slice() {
                [] => json!(0),
                [from, degrees] if is(from, "from") => {
                    json!(angle(std::slice::from_ref(*degrees), context)?)
                }
                _ => return Err("conic-gradient() starts with from <angle> at <position>".into()),
            };
        }
        _ => return Err("use linear-gradient(), radial-gradient() or conic-gradient()".into()),
    }
    made["s"] = json!(stops(&parts, kind == "conic", space, context)?);
    Ok(made)
}

fn is(token: &Token, word: &str) -> bool {
    matches!(token, Token::Ident(found) if found == word)
}

fn named(tokens: &[&Token], word: &str) -> Option<usize> {
    tokens.iter().position(|token| is(token, word))
}

fn direction(sides: &[&Token]) -> Outcome<Json> {
    let side = |word| i32::from(named(sides, word).is_some());
    let (x, y) = (side("right") - side("left"), side("bottom") - side("top"));
    if (x, y) == (0, 0) {
        return Err("a direction is to top, right, bottom or left, or two of them".into());
    }
    Ok(json!([x, y]))
}

fn extent(head: &[&Token], context: &Context) -> Outcome<(bool, Json)> {
    let (mut shape, mut extent, mut sizes) = (None, "farthest-corner", Vec::new());
    for token in head {
        match token {
            Token::Ident(word) if word == "circle" || word == "ellipse" => shape = Some(word),
            Token::Ident(word) if word.ends_with("-side") || word.ends_with("-corner") => {
                extent = word
            }
            token => sizes.push(expression(std::slice::from_ref(*token), true, context)?.json()),
        }
    }
    let circle = shape.map_or(sizes.len() == 1, |shape| shape == "circle");
    let size = match sizes.as_slice() {
        [] => json!(extent),
        [first, .., last] => json!([first, last]),
        [both] => json!([both, both]),
    };
    Ok((circle, size))
}

fn stops(parts: &[&[Token]], conic: bool, space: &str, context: &Context) -> Outcome<Vec<Json>> {
    let mut found: Vec<([f64; 4], Json)> = Vec::new();
    for part in parts {
        let tokens = words(part);
        let Some(first) = tokens.first() else {
            return Err("a colour stop is empty".into());
        };
        if evaluate(std::slice::from_ref(*first), context).is_ok() {
            return Err("a lone position between two stops is not supported; add a stop with the middle colour".into());
        }
        let colour = colour::parse(first, context)?;
        let mut places = Vec::new();
        for token in &tokens[1..] {
            places.push(match evaluate(std::slice::from_ref(*token), context)? {
                Quantity::Angle(degrees) if conic => json!([0, degrees / 3.6]),
                quantity => quantity
                    .expr()
                    .ok_or("a stop's position is a length or a percentage")?
                    .json(),
            });
        }
        if places.is_empty() {
            places.push(Json::Null);
        }
        found.extend(places.into_iter().map(|place| (colour, place)));
    }
    if found.len() < 2 {
        return Err("a gradient needs at least two colour stops".into());
    }
    if found.len() > MAX_CSS_STOPS {
        return Err(format!("a gradient has at most {MAX_CSS_STOPS} stops"));
    }
    if space != "srgb" {
        found = subdivided(found, space)?;
    }
    Ok(found
        .into_iter()
        .map(|(colour, place)| json!([hex(colour), place]))
        .collect())
}

fn subdivided(found: Vec<([f64; 4], Json)>, space: &str) -> Outcome<Vec<([f64; 4], Json)>> {
    let count = found.len();
    let mut places: Vec<Option<[f64; 2]>> = Vec::new();
    for (_, place) in &found {
        let pair = place.as_array().map(Vec::as_slice);
        places.push(match (place, pair) {
            (Json::Null, _) => None,
            (_, Some([px, share])) => px
                .as_f64()
                .zip(share.as_f64())
                .map(|(px, share)| [px, share]),
            _ => match place.as_f64() {
                Some(px) => Some([px, 0.0]),
                None => return Err(format!("'in {space}' needs plain stops")),
            },
        });
    }
    places[0].get_or_insert([0.0, 0.0]);
    places[count - 1].get_or_insert([0.0, 100.0]);
    let between = |from: [f64; 2], to: [f64; 2], share: f64| {
        [0, 1].map(|index: usize| from[index] + (to[index] - from[index]) * share)
    };
    for index in 1..count - 1 {
        if places[index].is_none() {
            let before = places[index - 1].unwrap_or_default();
            let ahead = (index..count).find(|at| places[*at].is_some());
            let ahead = ahead.unwrap_or(count - 1);
            let after = places[ahead].unwrap_or_default();
            places[index] = Some(between(before, after, 1.0 / (ahead - index + 1) as f64));
        }
    }
    let steps = ((MAX_CSS_STOPS - 1) / (count - 1)).clamp(1, 96);
    let mut made = Vec::new();
    for index in 0..count - 1 {
        let from = places[index].unwrap_or_default();
        let to = places[index + 1].unwrap_or_default();
        for step in 0..steps {
            let share = step as f64 / steps as f64;
            let mixed = blend(space, found[index].0, found[index + 1].0, share)?;
            made.push((mixed, json!(between(from, to, share))));
        }
    }
    made.push((found[count - 1].0, json!(places[count - 1])));
    Ok(made)
}
