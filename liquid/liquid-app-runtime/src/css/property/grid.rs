use super::{Outcome, Props, expression};
use crate::MAX_GRID_LINES;
use crate::css::tokens::{Token, split, trimmed, words};
use crate::css::value::{Context, Quantity, evaluate};
use serde_json::{Value as Json, json};

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let json = match name {
        "grid-template-columns" | "grid-template-rows" => template(value, context)?,
        "grid-auto-columns" | "grid-auto-rows" => {
            let words = words(value);
            within(words.len())?;
            let tracks = words.into_iter().map(|word| track(word, context));
            json!(tracks.collect::<Outcome<Vec<Json>>>()?)
        }
        "grid-template" => return both(value, context, out),
        "grid-template-areas" => areas(value)?,
        "grid-row" => return span(["grid-row-start", "grid-row-end"], value, out),
        "grid-column" => return span(["grid-column-start", "grid-column-end"], value, out),
        "grid-area" => return area(value, out),
        _ => placement(value)?,
    };
    out.push((name, json));
    Ok(())
}

fn within(count: usize) -> Outcome {
    match count > MAX_GRID_LINES {
        true => Err(format!("a grid has at most {MAX_GRID_LINES} tracks")),
        false => Ok(()),
    }
}

fn both(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    if value.iter().any(|token| matches!(token, Token::Text(_))) {
        return Err(
            "write grid-template-areas, grid-template-rows and grid-template-columns separately"
                .into(),
        );
    }
    let halves = split(value, &Token::Delim('/'));
    let [rows, columns] = halves.as_slice() else {
        return Err("it is <rows> / <columns>".into());
    };
    out.push(("grid-template-rows", template(rows, context)?));
    out.push(("grid-template-columns", template(columns, context)?));
    Ok(())
}

fn areas(value: &[Token]) -> Outcome<Json> {
    let words = words(value);
    within(words.len())?;
    let rows = words.into_iter().map(|row| match row {
        Token::Text(row) => {
            let cells: Vec<&str> = row.split_whitespace().collect();
            within(cells.len())?;
            Ok(json!(cells))
        }
        Token::Ident(none) if none == "none" => Ok(json!([])),
        _ => {
            Err("it takes one quoted row per line, for example \"head head\" \"side main\"".into())
        }
    });
    Ok(json!(rows.collect::<Outcome<Vec<Json>>>()?))
}

fn span(names: [&'static str; 2], value: &[Token], out: &mut Props) -> Outcome {
    let halves = split(value, &Token::Delim('/'));
    let start = placement(halves[0])?;
    let end = match halves.get(1) {
        Some(end) => placement(end)?,
        None if start.is_string() => start.clone(),
        None => json!("auto"),
    };
    out.push((names[0], start));
    out.push((names[1], end));
    Ok(())
}

fn area(value: &[Token], out: &mut Props) -> Outcome {
    let parts = split(value, &Token::Delim('/'));
    let parts: Vec<Json> = parts.into_iter().map(placement).collect::<Outcome<_>>()?;
    let fill = |index: usize, from: usize| {
        let named = parts.get(from).filter(|part| part.is_string()).cloned();
        parts.get(index).cloned().or(named).unwrap_or(json!("auto"))
    };
    out.push(("grid-row-start", fill(0, 0)));
    out.push(("grid-column-start", fill(1, 0)));
    out.push(("grid-row-end", fill(2, 0)));
    let column = usize::from(parts.len() > 1);
    out.push(("grid-column-end", fill(3, column)));
    Ok(())
}

fn placement(value: &[Token]) -> Outcome<Json> {
    let limit = MAX_GRID_LINES as f64;
    let whole = |number: f64| {
        if number.fract() == 0.0 && number != 0.0 && number.abs() <= limit {
            Ok(number as i64)
        } else {
            Err(format!(
                "a grid line is a whole number from 1 to {MAX_GRID_LINES}"
            ))
        }
    };
    match words(value).as_slice() {
        [Token::Ident(auto)] => Ok(json!(auto)),
        [Token::Number(line)] => Ok(json!(whole(*line)?)),
        [Token::Ident(span), Token::Number(count)] | [Token::Number(count), Token::Ident(span)]
            if span == "span" =>
        {
            Ok(json!({"span": whole(count.abs())?}))
        }
        _ => Err("use a line number, span <n>, an area name or auto".into()),
    }
}

fn track(token: &Token, context: &Context) -> Outcome<Json> {
    match token {
        Token::Ident(word) if matches!(word.as_str(), "auto" | "min-content" | "max-content") => {
            Ok(json!(word))
        }
        Token::Function(name, args) if name == "minmax" => {
            let both = split(args, &Token::Comma);
            let [[min], [max]] = both.as_slice() else {
                return Err("minmax() takes two sizes".into());
            };
            let min = track(min, context)?;
            if min.get("fr").is_some() {
                return Err("minmax() cannot start with fr; use minmax(0, 1fr)".into());
            }
            Ok(json!({"minmax": [min, track(max, context)?]}))
        }
        Token::Function(name, args) if name == "fit-content" => {
            Ok(json!({"fit": expression(trimmed(args), true, context)?.json()}))
        }
        token => match evaluate(std::slice::from_ref(token), context)? {
            Quantity::Share(share) if share >= 0.0 => Ok(json!({"fr": share})),
            quantity => {
                let expr = quantity
                    .expr()
                    .ok_or("a track is a length, a percentage, fr, auto or minmax()")?;
                Ok(expr.json())
            }
        },
    }
}

fn template(value: &[Token], context: &Context) -> Outcome<Json> {
    if matches!(value, [Token::Ident(none)] if none == "none") {
        return Ok(json!([]));
    }
    if value
        .iter()
        .any(|token| matches!(token, Token::Ident(sub) if sub == "subgrid" || sub == "masonry"))
    {
        return Err("give the inner grid its own tracks".into());
    }
    let (mut list, mut count) = (Vec::new(), 0);
    let names = |inner: &[Token]| {
        words(inner)
            .into_iter()
            .map(|name| json!({"line": name.to_string()}))
            .collect::<Vec<_>>()
    };
    for word in words(value) {
        match word {
            Token::Group('[', inner) => list.extend(names(inner)),
            Token::Function(repeat, args) if repeat == "repeat" => {
                let comma = args
                    .iter()
                    .position(|token| *token == Token::Comma)
                    .ok_or("repeat() is repeat(3, 1fr)")?;
                let tracks: Vec<Json> = words(&args[comma + 1..])
                    .into_iter()
                    .map(|word| track(word, context))
                    .collect::<Outcome<_>>()?;
                match trimmed(&args[..comma]) {
                    [Token::Number(times)] if times.fract() == 0.0 && *times >= 1.0 => {
                        let times = *times as usize;
                        count += times.saturating_mul(tracks.len());
                        within(count)?;
                        list.push(json!({"repeat": times, "tracks": tracks}));
                    }
                    [Token::Ident(fill)] if fill == "auto-fill" || fill == "auto-fit" => {
                        count += tracks.len();
                        list.push(json!({"repeat": fill, "tracks": tracks}));
                    }
                    _ => return Err("repeat() takes a whole number, auto-fill or auto-fit".into()),
                }
            }
            word => {
                count += 1;
                list.push(track(word, context)?);
            }
        }
        within(count.max(list.len()))?;
    }
    Ok(json!(list))
}
