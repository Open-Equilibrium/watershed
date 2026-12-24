use super::{
    MISSING, NEGATIVE, Outcome, PERCENT, Props, arguments, bounded, choice, is, layers, length,
    longhands, misplaced, numbers, once, time, unknown,
};
use crate::css::tokens::{Token, print, split, words};
use crate::css::value::{Context, Quantity, evaluate};
use serde_json::{Value as Json, json};

type Reader<'r> = dyn Fn(&[Token]) -> Outcome<Json> + 'r;

const DIRECTIONS: &str = "normal reverse alternate alternate-reverse";
const FILLS: &str = "none forwards backwards both";
const STATES: &str = "running paused";
const UNMOVED: &str = "points x1 y1 x2 y2 dx dy fx fy";

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let json = match name {
        "transition" => return transition(value, context, out),
        "animation" => return animation(value, context, out),
        "animation-range" => return ranges(value, context, out),
        "animation-range-start" => json!(layers(value, |layer| lone(layer, 0, context))?),
        "animation-range-end" => json!(layers(value, |layer| lone(layer, 100, context))?),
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
        "animation-timeline" => json!(layers(value, timeline)?),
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
        "cubic-bezier" if arguments(args, 4)?.len() < 4 => Err(MISSING.into()),
        "cubic-bezier" => match numbers(args, context)?.as_slice() {
            [x1, y1, x2, y2] if (0.0..=1.0).contains(x1) && (0.0..=1.0).contains(x2) => {
                Ok(json!(["cb", x1, y1, x2, y2]))
            }
            _ => Err("cubic-bezier() takes four numbers, the first and third from 0 to 1".into()),
        },
        "steps" => {
            let parts = arguments(args, 2)?;
            let edge = match parts.get(1).map(|edge| print(edge)).as_deref() {
                None | Some("end" | "jump-end") => "end",
                Some("start" | "jump-start") => "start",
                Some("jump-none") => "none",
                Some("jump-both") => "both",
                Some(_) => return Err(misplaced(parts[1])),
            };
            let least = if edge == "none" { 2.0 } else { 1.0 };
            match evaluate(parts[0], context)? {
                Quantity::Number(count) if count >= least && count.fract() == 0.0 => {
                    Ok(json!(["steps", count.min(1000.0), edge]))
                }
                _ => Err(misplaced(parts[0])),
            }
        }
        "linear" => {
            let mut points = Vec::new();
            for part in split(args, &Token::Comma) {
                let (mut output, mut inputs, mut late) = (None, Vec::new(), false);
                for word in words(part) {
                    let word = std::slice::from_ref(word);
                    match evaluate(word, context)? {
                        Quantity::Number(number) => {
                            once(&mut output, number, word)?;
                            late = !inputs.is_empty();
                        }
                        Quantity::Percent(share) if inputs.len() < 2 && !late => {
                            inputs.push(Some(share / 100.0));
                        }
                        Quantity::Percent(_) => return Err(misplaced(word)),
                        _ => {
                            return Err("linear() takes numbers with optional percentages".into());
                        }
                    }
                }
                if output.is_none() {
                    return Err(MISSING.into());
                }
                if inputs.is_empty() {
                    inputs.push(None);
                }
                points.extend(inputs.into_iter().map(|input| [output, input]));
            }
            Ok(json!(["linear", timed(bounded(points)?)?]))
        }
        _ => Err(EASES.into()),
    }
}

fn timed(mut points: Vec<[Option<f64>; 2]>) -> Outcome<Vec<[f64; 2]>> {
    let last = points.len() - 1;
    if last == 0 {
        return Err(MISSING.into());
    }
    points[0][1].get_or_insert(0.0);
    let most = points.iter().filter_map(|point| point[1]);
    let most = most.fold(1.0, f64::max);
    points[last][1].get_or_insert(most);
    let mut before = (0, f64::MIN);
    let mut made: Vec<[f64; 2]> = Vec::new();
    for (index, [output, input]) in points.iter().enumerate() {
        let Some(input) = input else { continue };
        let input = input.max(before.1);
        for (between, point) in points.iter().enumerate().take(index).skip(before.0 + 1) {
            let share = (between - before.0) as f64 / (index - before.0) as f64;
            let at = before.1 + (input - before.1) * share;
            made.push([point[0].unwrap_or(0.0), at]);
        }
        made.push([output.unwrap_or(0.0), input]);
        before = (index, input);
    }
    Ok(made)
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
        [Token::Ident(custom)] if custom.starts_with("--") => Ok(json!([custom])),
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
    let several = value.contains(&Token::Comma);
    layers(value, |layer| {
        let (mut name, mut curve, mut times) = (None, None, Vec::new());
        for word in words(layer) {
            let alone = std::slice::from_ref(word);
            if let Ok(found) = time(alone, context) {
                if times.len() == 2 {
                    return Err(misplaced(alone));
                }
                times.push(found);
            } else if let Ok(found) = ease(alone, context) {
                once(&mut curve, found, alone)?;
            } else {
                once(&mut name, transitioned(alone)?, alone)?;
                if several && is(alone, "none") {
                    return Err(misplaced(alone));
                }
            }
        }
        names.push(name.unwrap_or(json!("all")));
        eases.push(curve.unwrap_or(json!(["cb", 0.25, 0.1, 0.25, 1])));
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

fn timeline(value: &[Token]) -> Outcome<Json> {
    const HINT: &str = "use auto, none, view() or scroll(), for example scroll(root)";
    let [Token::Function(name, args)] = value else {
        return choice(value, "auto none").map_err(|_| HINT.into());
    };
    if name == "view" {
        let axis = match args.is_empty() {
            true => json!("block"),
            false => choice(args, "block inline x y").map_err(
                |_| "view() takes block, inline, x or y; for an inset use animation-range",
            )?,
        };
        return Ok(json!(["view", axis]));
    }
    if name != "scroll" {
        return Err(HINT.into());
    }
    let (mut scroller, mut axis) = (None, None);
    for word in words(args) {
        let word = std::slice::from_ref(word);
        match choice(word, "root nearest self") {
            Ok(found) => once(&mut scroller, found, word)?,
            Err(_) => once(&mut axis, choice(word, "block inline x y")?, word)?,
        }
    }
    let scroller = scroller.unwrap_or(json!("nearest"));
    Ok(json!([scroller, axis.unwrap_or(json!("block"))]))
}

const PARTS: &str = "cover contain entry exit entry-crossing exit-crossing";

fn edge(value: &mut &[Token], usual: u8, context: &Context) -> Outcome<Json> {
    let (first, rest) = value.split_first().ok_or(MISSING)?;
    let word = std::slice::from_ref(first);
    let far = |value| length(value, PERCENT | NEGATIVE, "", context);
    let name = match first {
        Token::Ident(_) if is(word, "normal") => {
            *value = rest;
            return Ok(json!("normal"));
        }
        Token::Ident(_) => choice(word, PARTS)?,
        _ => {
            *value = rest;
            return Ok(json!(["cover", far(word)?]));
        }
    };
    *value = rest;
    match rest.split_first() {
        Some((next, rest)) if !matches!(next, Token::Ident(_)) => {
            *value = rest;
            Ok(json!([name, far(std::slice::from_ref(next))?]))
        }
        _ => Ok(json!([name, [0, usual]])),
    }
}

fn lone(value: &[Token], usual: u8, context: &Context) -> Outcome<Json> {
    let given: Vec<Token> = words(value).into_iter().cloned().collect();
    let mut rest = given.as_slice();
    let found = edge(&mut rest, usual, context)?;
    match rest.is_empty() {
        true => Ok(found),
        false => Err(misplaced(rest)),
    }
}

fn ranges(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let both = layers(value, |layer| {
        let given: Vec<Token> = words(layer).into_iter().cloned().collect();
        let mut rest = given.as_slice();
        let from = edge(&mut rest, 0, context)?;
        let named = matches!(given.first(), Some(Token::Ident(_)));
        let to = match rest.is_empty() {
            true if named && from != "normal" => json!([from[0], [0, 100]]),
            true => json!("normal"),
            false => edge(&mut rest, 100, context)?,
        };
        match rest.is_empty() {
            true => Ok((from, to)),
            false => Err(misplaced(rest)),
        }
    })?;
    let (from, to): (Vec<Json>, Vec<Json>) = both.into_iter().unzip();
    out.push(("animation-range-start", json!(from)));
    out.push(("animation-range-end", json!(to)));
    Ok(())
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
        let mut given = [false; 8];
        for word in words(layer) {
            let alone = std::slice::from_ref(word);
            let timed = |_: &[Token]| match word {
                Token::Number(_) => Err(String::new()),
                _ => time(alone, context).map(|found| json!(found)),
            };
            let readers: [(usize, &Reader); 8] = [
                (1, &timed),
                (3, &timed),
                (2, &|word| ease(word, context)),
                (4, &|word| count(word, context)),
                (5, &|word| choice(word, DIRECTIONS)),
                (6, &|word| choice(word, FILLS)),
                (7, &|word| choice(word, STATES)),
                (0, &animation_name),
            ];
            let read = |(at, read): &(usize, &Reader)| {
                let found = read(alone).ok().filter(|_| !given[*at]);
                found.map(|found| (*at, found))
            };
            let (at, found) = match readers.iter().find_map(read) {
                Some(found) => found,
                None if given[0] => return Err(misplaced(alone)),
                None => (0, animation_name(alone)?),
            };
            row[at] = found;
            given[at] = true;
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
    out.push(("animation-timeline", json!(["auto"])));
    out.push(("animation-range-start", json!(["normal"])));
    out.push(("animation-range-end", json!(["normal"])));
    Ok(())
}
