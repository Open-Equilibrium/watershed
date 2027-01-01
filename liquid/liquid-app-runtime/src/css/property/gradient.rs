use super::position::centre;
use super::{MISSING, Outcome, angle, expression, misplaced, once};
use crate::MAX_CSS_STOPS;
use crate::css::colour::{self, Rgba, Shade, hex};
use crate::css::colour_space::Way;
use crate::css::tokens::{Token, split, words};
use crate::css::value::{Context, Quantity, evaluate};
use serde_json::{Value as Json, json};

pub fn gradient(name: &str, args: &[Token], context: &Context) -> Outcome<Json> {
    let old = name.starts_with("-webkit-");
    if name == "-webkit-gradient" {
        return Err("use linear-gradient() or radial-gradient()".into());
    }
    let kind = name
        .trim_start_matches("-webkit-")
        .trim_start_matches("repeating-")
        .trim_end_matches("-gradient");
    let mut parts = split(args, &Token::Comma);
    let first = words(parts.first().copied().unwrap_or(&[]));
    let coloured = |token: &&Token| colour::parse(token, context).is_ok();
    let (mut head, mut way) = (Vec::new(), None);
    if !first.is_empty() && !first.first().is_some_and(coloured) {
        head = first;
        parts.remove(0);
    }
    if let Some(at) = named(&head, "in") {
        let (found, used) = Way::read(&head[at + 1..])?;
        way = Some(found);
        head.drain(at..=at + used);
    }
    let way = way.unwrap_or_else(|| {
        let modern = parts.iter().filter_map(|part| words(part).first().copied());
        Way::new(match modern.into_iter().any(colour::modern) {
            true => "oklab",
            false => "srgb",
        })
    });
    let middle = named(&head, "at").map_or_else(Vec::new, |at| head.split_off(at));
    let mut made = json!({"g": kind});
    if name
        .trim_start_matches("-webkit-")
        .starts_with("repeating-")
    {
        made["r"] = json!(true);
    }
    if let [at] = middle.as_slice() {
        return Err(misplaced(std::slice::from_ref(*at)));
    }
    if kind != "linear" {
        made["at"] = centre(middle.get(1..).unwrap_or_default(), context)?;
    }
    match kind {
        "linear" => match head.as_slice() {
            [] => made["a"] = json!(180),
            [to, sides @ ..] if is(to, "to") => made["to"] = direction(sides)?,
            sides if old && direction(sides).is_ok() => {
                let turned = direction(sides)?;
                let back = |at: usize| -turned[at].as_i64().unwrap_or(0);
                made["to"] = json!([back(0), back(1)]);
            }
            [degrees] if old => {
                made["a"] = json!(90.0 - angle(std::slice::from_ref(*degrees), context)?);
            }
            [degrees] => made["a"] = json!(angle(std::slice::from_ref(*degrees), context)?),
            [_, more, ..] => return Err(misplaced(std::slice::from_ref(*more))),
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
                [from, _, more, ..] if is(from, "from") => {
                    return Err(misplaced(std::slice::from_ref(*more)));
                }
                _ => return Err("conic-gradient() starts with from <angle> at <position>".into()),
            };
        }
        _ => return Err("use linear-gradient(), radial-gradient() or conic-gradient()".into()),
    }
    made["s"] = json!(stops(&parts, kind == "conic", &way, context)?);
    Ok(made)
}

type Stop<C = Shade> = (Option<C>, Json);

fn is(token: &Token, word: &str) -> bool {
    matches!(token, Token::Ident(found) if found == word)
}

fn named(tokens: &[&Token], word: &str) -> Option<usize> {
    tokens.iter().position(|token| is(token, word))
}

fn direction(sides: &[&Token]) -> Outcome<Json> {
    let side = |word| i32::from(named(sides, word).is_some());
    let (x, y) = (side("right") - side("left"), side("bottom") - side("top"));
    if sides.is_empty() {
        return Err(MISSING.into());
    }
    if (x, y) == (0, 0) && sides.len() > 1 {
        return Err(misplaced(std::slice::from_ref(sides[1])));
    }
    if (x, y) == (0, 0) {
        return Err("a direction is to top, right, bottom or left, or two of them".into());
    }
    if let Some(side) = sides.get((x.abs() + y.abs()) as usize) {
        return Err(misplaced(std::slice::from_ref(*side)));
    }
    Ok(json!([x, y]))
}

fn extent(head: &[&Token], context: &Context) -> Outcome<(bool, Json)> {
    let (mut shape, mut extent, mut sizes) = (None, None, Vec::new());
    for token in head {
        let alone = std::slice::from_ref(*token);
        match token {
            Token::Ident(word) if word == "circle" || word == "ellipse" => {
                once(&mut shape, word, alone)?;
            }
            Token::Ident(word) if word.ends_with("-side") || word.ends_with("-corner") => {
                once(&mut extent, word, alone)?;
            }
            token => sizes.push(expression(std::slice::from_ref(*token), true, context)?.json()),
        }
    }
    let circle = shape.map_or(sizes.len() == 1, |shape| shape == "circle");
    let size = match (sizes.as_slice(), extent) {
        ([], extent) => json!(extent.map_or("farthest-corner", String::as_str)),
        ([both], None) if circle => json!([both, both]),
        ([_], None) => return Err(MISSING.into()),
        ([across, down], None) if !circle => json!([across, down]),
        _ => {
            let last = head
                .last()
                .map_or(&[][..], |word| std::slice::from_ref(*word));
            return Err(misplaced(last));
        }
    };
    Ok((circle, size))
}

fn stops(parts: &[&[Token]], conic: bool, way: &Way, context: &Context) -> Outcome<Vec<Json>> {
    let mut found: Vec<Stop> = Vec::new();
    for part in parts {
        let tokens = words(part);
        let Some(first) = tokens.first() else {
            return Err("a colour stop is empty".into());
        };
        let hint = evaluate(std::slice::from_ref(*first), context).is_ok();
        if hint && found.last().is_none_or(|(colour, _)| colour.is_none()) {
            return Err("a lone position belongs between two colour stops".into());
        }
        let colour = match hint {
            true => None,
            false => Some(colour::read(first, context)?),
        };
        let most = if hint { 1 } else { 3 };
        if let Some(token) = tokens.get(most) {
            return Err(misplaced(std::slice::from_ref(*token)));
        }
        let mut places = Vec::new();
        for token in &tokens[usize::from(!hint)..] {
            if matches!(token, Token::Ident(_) | Token::Hash(_)) {
                return Err(misplaced(std::slice::from_ref(*token)));
            }
            places.push(match evaluate(std::slice::from_ref(*token), context)? {
                Quantity::Angle(degrees) if conic => json!([0, degrees / 3.6]),
                quantity => quantity
                    .expr()
                    .ok_or_else(|| misplaced(std::slice::from_ref(*token)))?
                    .json(),
            });
        }
        if places.is_empty() {
            places.push(Json::Null);
        }
        found.extend(places.into_iter().map(|place| (colour.clone(), place)));
    }
    let lonely = found.last().is_some_and(|(colour, _)| colour.is_none());
    if found.len() < 2 || lonely {
        return Err("a gradient needs at least two colour stops".into());
    }
    if found.len() > MAX_CSS_STOPS {
        return Err(format!("a gradient has at most {MAX_CSS_STOPS} stops"));
    }
    let wide = found
        .iter()
        .filter_map(|(colour, _)| colour.as_ref())
        .any(|colour| {
            let held = -1.0 / 512.0..=1.0 + 1.0 / 512.0;
            colour.rgba.iter().any(|value| !held.contains(value)) || colour.none.contains(&true)
        });
    let stops = match wide || !way.is_srgb() {
        true => subdivided(&found, way)?,
        false => found
            .into_iter()
            .map(|(colour, place)| (colour.map(|colour| colour.rgba), place))
            .collect(),
    };
    Ok(stops
        .into_iter()
        .map(|(colour, place)| json!([colour.map(hex), place]))
        .collect())
}

fn subdivided(found: &[Stop], way: &Way) -> Outcome<Vec<Stop<Rgba>>> {
    let count = found.len();
    let mut places: Vec<Option<[f64; 2]>> = Vec::new();
    for (_, place) in found {
        let pair = place.as_array().map(Vec::as_slice);
        places.push(match (place, pair) {
            (Json::Null, _) => None,
            (_, Some([px, share])) => px
                .as_f64()
                .zip(share.as_f64())
                .map(|(px, share)| [px, share]),
            _ => match place.as_f64() {
                Some(px) => Some([px, 0.0]),
                None => return Err("a colour space needs plain stops".into()),
            },
        });
    }
    places[0].get_or_insert([0.0, 0.0]);
    places[count - 1].get_or_insert([0.0, 100.0]);
    let mut least = places[0].unwrap_or_default();
    for place in places.iter_mut().flatten() {
        if place.iter().zip(least).all(|(at, least)| *at <= least) {
            *place = least;
        }
        least = *place;
    }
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
    let most = ((MAX_CSS_STOPS - 1) / (count - 1)).max(1);
    let steps = most.min(if way.turns() { 96 } else { 32 });
    let mut made = Vec::new();
    for index in 0..count - 1 {
        let Some(first) = &found[index].0 else {
            continue;
        };
        let from = places[index].unwrap_or_default();
        let hint = places[index + 1].filter(|_| found[index + 1].0.is_none());
        let next = index + 1 + usize::from(hint.is_some());
        let to = places[next].unwrap_or_default();
        let bend = match hint {
            None => 1.0,
            Some(hint) => {
                let far = |at: [f64; 2]| [at[0] - from[0], at[1] - from[1]];
                let (near, whole) = (far(hint), far(to));
                if (near[0] * whole[1] - near[1] * whole[0]).abs() > 1e-6 {
                    return Err("a hint in this colour space needs the unit of its stops".into());
                }
                let whole = whole[0] + whole[1];
                let share = match whole.abs() < 1e-6 {
                    true => 0.5,
                    false => (near[0] + near[1]) / whole,
                };
                0.5_f64.ln() / share.clamp(1e-6, 1.0 - 1e-6).ln()
            }
        };
        let last = found[next].0.as_ref().unwrap_or(first);
        for step in 0..steps {
            let share = step as f64 / steps as f64;
            let mixed = way.blend(first, last, share.powf(bend));
            made.push((Some(mixed), json!(between(from, to, share))));
        }
    }
    let last = found[count - 1].0.as_ref().map(|colour| colour.rgba);
    made.push((last, json!(places[count - 1])));
    Ok(made)
}
