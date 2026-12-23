use super::{Outcome, Props, expression, misplaced};
use crate::MAX_GRID_LINES;
use crate::css::tokens::{Token, split, trimmed, words};
use crate::css::value::{Context, Quantity, evaluate};
use serde_json::{Value as Json, json};
use std::collections::HashMap;

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let json = match name {
        "grid-template-columns" | "grid-template-rows" => template(value, context)?,
        "grid-auto-columns" | "grid-auto-rows" => {
            let words = words(value);
            within(words.len())?;
            let tracks = words.into_iter().map(|word| track(word, context));
            json!(tracks.collect::<Outcome<Vec<Json>>>()?)
        }
        "grid" => return whole(value, context, out),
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

const FLOW: &str = "auto-flow";

fn reset(out: &mut Props) {
    out.push(("grid-template-rows", json!([])));
    out.push(("grid-template-columns", json!([])));
    out.push(("grid-template-areas", json!([])));
}

fn halved(value: &[Token], most: usize) -> Outcome<Vec<&[Token]>> {
    let parts = split(value, &Token::Delim('/'));
    match parts.get(most) {
        Some(part) => Err(misplaced(part)),
        None => Ok(parts),
    }
}

fn both(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    reset(out);
    let halves = halved(value, 2)?;
    if value.iter().any(|token| matches!(token, Token::Text(_))) {
        return drawn(&halves, context, out);
    }
    match halves.as_slice() {
        [none] if super::is(trimmed(none), "none") => {}
        [rows, columns] => {
            out.push(("grid-template-rows", template(rows, context)?));
            out.push(("grid-template-columns", template(columns, context)?));
        }
        _ => return Err("it is <rows> / <columns>, or quoted rows with their heights".into()),
    }
    Ok(())
}

fn drawn(halves: &[&[Token]], context: &Context, out: &mut Props) -> Outcome {
    let (mut cells, mut rows, mut sized) = (Vec::new(), Vec::new(), true);
    for word in words(halves[0]) {
        match word {
            Token::Text(_) => {
                if !sized {
                    rows.push(Token::Ident("auto".into()));
                }
                sized = false;
                cells.push(word.clone());
            }
            Token::Group('[', _) => {
                if !sized {
                    rows.push(Token::Ident("auto".into()));
                }
                sized = true;
                rows.push(word.clone());
            }
            word if sized => return Err(misplaced(std::slice::from_ref(word))),
            word => {
                sized = true;
                rows.push(word.clone());
            }
        }
    }
    if !sized {
        rows.push(Token::Ident("auto".into()));
    }
    out.push(("grid-template-areas", areas(&cells)?));
    out.push(("grid-template-rows", template(&rows, context)?));
    if let Some(columns) = halves.get(1) {
        out.push(("grid-template-columns", template(columns, context)?));
    }
    Ok(())
}

fn flowing(value: &[Token]) -> Option<(bool, Vec<Token>)> {
    let words = words(value);
    let named = |word: &Token, name: &str| matches!(word, Token::Ident(found) if found == name);
    let flows = words.iter().any(|word| named(word, FLOW));
    let dense = words.iter().any(|word| named(word, "dense"));
    let rest = words
        .into_iter()
        .filter(|word| !named(word, FLOW) && !named(word, "dense"));
    flows.then(|| (dense, rest.cloned().collect()))
}

fn whole(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    out.push(("grid-auto-rows", json!(["auto"])));
    out.push(("grid-auto-columns", json!(["auto"])));
    out.push(("grid-auto-flow", json!("row")));
    let halves = split(value, &Token::Delim('/'));
    let [rows, columns] = halves.as_slice() else {
        return both(value, context, out);
    };
    let (way, (dense, tracks), fixed, sizes, template_name) =
        match (flowing(rows), flowing(columns)) {
            (Some(flow), None) => (
                "row",
                flow,
                columns,
                "grid-auto-rows",
                "grid-template-columns",
            ),
            (None, Some(flow)) => (
                "column",
                flow,
                rows,
                "grid-auto-columns",
                "grid-template-rows",
            ),
            _ => return both(value, context, out),
        };
    reset(out);
    out.push((template_name, template(fixed, context)?));
    out.push((
        "grid-auto-flow",
        json!(format!("{way}{}", if dense { " dense" } else { "" })),
    ));
    match tracks.is_empty() {
        true => Ok(()),
        false => declare(sizes, &tracks, context, out),
    }
}

fn areas(value: &[Token]) -> Outcome<Json> {
    if super::is(value, "none") {
        return Ok(json!([]));
    }
    let words = words(value);
    within(words.len())?;
    let rows = words.into_iter().map(|row| match row {
        Token::Text(row) => {
            let cells: Vec<&str> = row.split_whitespace().collect();
            within(cells.len())?;
            Ok(cells)
        }
        Token::Ident(none) if none == "none" => Err(misplaced(std::slice::from_ref(row))),
        _ => {
            Err("it takes one quoted row per line, for example \"head head\" \"side main\"".into())
        }
    });
    let rows = rows.collect::<Outcome<Vec<Vec<&str>>>>()?;
    if !is_drawn_square(&rows) {
        return Err(misplaced(value));
    }
    Ok(json!(rows))
}

fn is_drawn_square(rows: &[Vec<&str>]) -> bool {
    let mut held: HashMap<&str, [usize; 5]> = HashMap::new();
    for (row, cells) in rows.iter().enumerate() {
        for (column, name) in cells.iter().enumerate() {
            let [_, bottom, left, right, count] =
                held.entry(name).or_insert([row, row, column, column, 0]);
            *bottom = row;
            (*left, *right) = ((*left).min(column), (*right).max(column));
            *count += 1;
        }
    }
    let wide = |row: &Vec<&str>| !row.is_empty() && row.len() == rows[0].len();
    let mut areas = held
        .iter()
        .filter(|(name, _)| !name.bytes().all(|letter| letter == b'.'));
    rows.iter().all(wide)
        && areas.all(|(_, [top, bottom, left, right, count])| {
            (bottom - top + 1) * (right - left + 1) == *count
        })
}

fn span(names: [&'static str; 2], value: &[Token], out: &mut Props) -> Outcome {
    let halves = halved(value, 2)?;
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
    let parts = halved(value, 4)?;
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
        [Token::Ident(span), Token::Ident(name)] | [Token::Ident(name), Token::Ident(span)]
            if span == "span" =>
        {
            Ok(json!({"span": 1, "line": name}))
        }
        [Token::Ident(name), Token::Number(line)] | [Token::Number(line), Token::Ident(name)] => {
            Ok(json!({"line": name, "nth": whole(*line)?}))
        }
        [Token::Ident(span), rest @ ..] if span == "span" => match rest {
            [Token::Ident(name), Token::Number(count)]
            | [Token::Number(count), Token::Ident(name)] => {
                Ok(json!({"span": whole(count.abs())?, "line": name}))
            }
            _ => Err("use span <n> <name>".into()),
        },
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
    if let [Token::Ident(word), ..] = trimmed(value)
        && (word == "subgrid" || word == "masonry")
    {
        return match (word.as_str(), trimmed(value).len()) {
            ("subgrid", 1) => Ok(json!("subgrid")),
            ("subgrid", _) => Err("write subgrid alone; its lines keep the names they have".into()),
            _ => Err("give the grid its own tracks".into()),
        };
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
                let (mut tracks, mut lines) = (Vec::new(), vec![Vec::new()]);
                for word in words(&args[comma + 1..]) {
                    if let Token::Group('[', inner) = word {
                        let last = lines.len() - 1;
                        lines[last].extend(words(inner).iter().map(ToString::to_string));
                        continue;
                    }
                    tracks.push(track(word, context)?);
                    lines.push(Vec::new());
                }
                match trimmed(&args[..comma]) {
                    [Token::Number(times)] if times.fract() == 0.0 && *times >= 1.0 => {
                        let times = *times as usize;
                        count = times.saturating_mul(tracks.len()).saturating_add(count);
                        within(count)?;
                        list.push(json!({"repeat": times, "tracks": tracks, "lines": lines}));
                    }
                    [Token::Ident(fill)] if fill == "auto-fill" || fill == "auto-fit" => {
                        count += tracks.len();
                        list.push(json!({"repeat": fill, "tracks": tracks, "lines": lines}));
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
