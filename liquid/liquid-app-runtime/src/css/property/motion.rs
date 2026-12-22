use super::{Outcome, Props, bounded, choice, is, layers, longhands, numbers, time, unknown};
use crate::css::tokens::{Token, print, split, words};
use crate::css::value::{Context, Quantity, evaluate};
use serde_json::{Value as Json, json};

const DIRECTIONS: &str = "normal reverse alternate alternate-reverse";
const FILLS: &str = "none forwards backwards both";
const STATES: &str = "running paused";
const UNMOVED: &str = "points x1 y1 x2 y2 dx dy fx fy";

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let json = match name {
        "transition" => return transition(value, context, out),
        "animation" => return animation(value, context, out),
        "transition-property" => json!(layers(value, transitioned)?),
        "transition-duration" | "animation-duration" => {
            json!(layers(value, |layer| Ok(time(layer, context)?.max(0.0)))?)
        }
        "transition-delay" | "animation-delay" => {
            json!(layers(value, |layer| time(layer, context))?)
        }
        "transition-timing-function" | "animation-timing-function" => {
            json!(layers(value, |layer| ease(layer, context))?)
        }
        "animation-name" => json!(layers(value, animation_name)?),
        "animation-iteration-count" => json!(layers(value, |layer| count(layer, context))?),
        "animation-direction" => json!(layers(value, |layer| choice(layer, DIRECTIONS))?),
        "animation-fill-mode" => json!(layers(value, |layer| choice(layer, FILLS))?),
        _ => json!(layers(value, |layer| choice(layer, STATES))?),
    };
    out.push((name, json));
    Ok(())
}

const EASES: &str =
    "use ease, linear, ease-in, ease-out, ease-in-out, cubic-bezier(), steps() or linear()";

pub fn ease(value: &[Token], context: &Context) -> Outcome<Json> {
    let (name, args) = match value {
        [Token::Ident(word)] => return named_ease(word).ok_or_else(|| EASES.into()),
        [Token::Function(name, args)] => (name.as_str(), args),
        _ => return Err(EASES.into()),
    };
    match name {
        "cubic-bezier" => match numbers(args, context)?.as_slice() {
            [x1, y1, x2, y2] if (0.0..=1.0).contains(x1) && (0.0..=1.0).contains(x2) => {
                Ok(json!(["cb", x1, y1, x2, y2]))
            }
            _ => Err("cubic-bezier() takes four numbers, the first and third from 0 to 1".into()),
        },
        "steps" => {
            let parts = split(args, &Token::Comma);
            let count = match evaluate(parts[0], context)? {
                Quantity::Number(count) if count >= 1.0 => count.floor().min(1000.0),
                _ => return Err("steps() starts with a whole number".into()),
            };
            let start = parts
                .get(1)
                .is_some_and(|edge| print(edge).contains("start"));
            Ok(json!(["steps", count, if start { "start" } else { "end" }]))
        }
        "linear" => {
            let mut points = Vec::new();
            for part in split(args, &Token::Comma) {
                let (mut output, mut input) = (0.0, Json::Null);
                for word in words(part) {
                    match evaluate(std::slice::from_ref(word), context)? {
                        Quantity::Number(number) => output = number,
                        Quantity::Percent(share) => input = json!(share / 100.0),
                        _ => {
                            return Err("linear() takes numbers with optional percentages".into());
                        }
                    }
                }
                points.push(json!([output, input]));
            }
            Ok(json!(["linear", bounded(points)?]))
        }
        _ => Err(EASES.into()),
    }
}

fn named_ease(word: &str) -> Option<Json> {
    Some(match word {
        "ease" => json!(["cb", 0.25, 0.1, 0.25, 1]),
        "linear" => json!(["cb", 0, 0, 1, 1]),
        "ease-in" => json!(["cb", 0.42, 0, 1, 1]),
        "ease-out" => json!(["cb", 0, 0, 0.58, 1]),
        "ease-in-out" => json!(["cb", 0.42, 0, 0.58, 1]),
        "step-start" => json!(["steps", 1, "start"]),
        "step-end" => json!(["steps", 1, "end"]),
        _ => return None,
    })
}

fn transitioned(value: &[Token]) -> Outcome<Json> {
    match value {
        [Token::Ident(all)] if all == "all" => Ok(json!("all")),
        [Token::Ident(none)] if none == "none" => Ok(json!([])),
        [Token::Ident(custom)] if custom.starts_with("--") => {
            Err("custom properties cannot be animated; name the property that uses it".into())
        }
        [Token::Ident(name)] if UNMOVED.split(' ').any(|still| still == name) => Ok(json!([])),
        [Token::Ident(name)] => longhands(name)
            .map(|names| json!(names))
            .ok_or_else(|| unknown(name)),
        _ => Err("name one property for each entry".into()),
    }
}

fn transition(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let (mut names, mut durations, mut eases, mut delays) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    layers(value, |layer| {
        let (mut name, mut curve, mut times) =
            (json!("all"), json!(["cb", 0.25, 0.1, 0.25, 1]), Vec::new());
        for word in words(layer) {
            let alone = std::slice::from_ref(word);
            if let Ok(found) = time(alone, context) {
                times.push(found);
            } else if let Ok(found) = ease(alone, context) {
                curve = found;
            } else {
                name = transitioned(alone)?;
            }
        }
        names.push(name);
        eases.push(curve);
        durations.push(times.first().copied().unwrap_or(0.0).max(0.0));
        delays.push(times.get(1).copied().unwrap_or(0.0));
        Ok(())
    })?;
    out.push(("transition-property", json!(names)));
    out.push(("transition-duration", json!(durations)));
    out.push(("transition-timing-function", json!(eases)));
    out.push(("transition-delay", json!(delays)));
    Ok(())
}

fn animation_name(value: &[Token]) -> Outcome<Json> {
    match value {
        [Token::Ident(name)] | [Token::Text(name)] => Ok(json!(name)),
        _ => Err("it names a @keyframes rule".into()),
    }
}

fn count(value: &[Token], context: &Context) -> Outcome<Json> {
    if is(value, "infinite") {
        return Ok(json!(-1));
    }
    match evaluate(value, context)? {
        Quantity::Number(times) if times >= 0.0 => Ok(json!(times)),
        _ => Err("use a number or infinite".into()),
    }
}

fn animation(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let mut columns: [Vec<Json>; 8] = Default::default();
    layers(value, |layer| {
        let mut row = [
            json!("none"),
            json!(0),
            json!(["cb", 0.25, 0.1, 0.25, 1]),
            json!(0),
            json!(1),
            json!("normal"),
            json!("none"),
            json!("running"),
        ];
        let mut times = 0;
        for word in words(layer) {
            let alone = std::slice::from_ref(word);
            if let Ok(found) = time(alone, context).and_then(|found| match word {
                Token::Number(_) => Err(String::new()),
                _ => Ok(found),
            }) {
                row[if times == 0 { 1 } else { 3 }] = json!(found);
                times += 1;
            } else if let Ok(found) = ease(alone, context) {
                row[2] = found;
            } else if let Ok(found) = count(alone, context) {
                row[4] = found;
            } else if let Ok(found) = choice(alone, DIRECTIONS) {
                row[5] = found;
            } else if row[6] == "none" && choice(alone, FILLS).is_ok() && !is(alone, "none") {
                row[6] = choice(alone, FILLS)?;
            } else if let Ok(found) = choice(alone, STATES) {
                row[7] = found;
            } else {
                row[0] = animation_name(alone)?;
            }
        }
        for (column, value) in columns.iter_mut().zip(row) {
            column.push(value);
        }
        Ok(())
    })?;
    let names = [
        "animation-name",
        "animation-duration",
        "animation-timing-function",
        "animation-delay",
        "animation-iteration-count",
        "animation-direction",
        "animation-fill-mode",
        "animation-play-state",
    ];
    for (name, column) in names.into_iter().zip(columns) {
        out.push((name, json!(column)));
    }
    Ok(())
}
