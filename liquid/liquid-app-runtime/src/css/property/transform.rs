use super::effect::functions;
use super::position::position;

use super::{
    MISSING, Outcome, Props, angle, arguments, at_most, expression, is, lengths, misplaced,
    numbers, px,
};
use crate::css::tokens::{Token, words};
use crate::css::value::{Context, UNWRITTEN};
use serde_json::{Value as Json, json};

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    if let Some(comma) = value.iter().position(|token| *token == Token::Comma) {
        return Err(misplaced(&value[comma..=comma]));
    }
    let json = match name {
        "transform-origin" => origin(value, context)?,
        "perspective-origin" | "object-position" => position(value, context)?,
        _ if is(value, "none") => json!([]),
        "translate" => {
            at_most(value, 3)?;
            let parts = lengths(value, context)?;
            let part = |index| parts.get(index).cloned().unwrap_or(json!(0));
            json!([["translate", part(0), part(1), part(2)]])
        }
        "rotate" => rotate(value, context)?,
        "scale" => {
            at_most(value, 3)?;
            let parts = numbers(value, context)?;
            let x = parts.first().copied().unwrap_or(1.0);
            let y = parts.get(1).copied().unwrap_or(x);
            json!([["scale", x, y, parts.get(2).copied().unwrap_or(1.0)]])
        }
        _ => json!(transform(value, context)?),
    };
    out.push((name, json));
    Ok(())
}

fn origin(value: &[Token], context: &Context) -> Outcome<Json> {
    at_most(value, 3)?;
    let parts = words(value);
    let is_side = |token: &&Token| matches!(token, Token::Ident(_));
    let deep = parts.len() == 3 && !parts.last().is_some_and(is_side);
    let flat: Vec<Token> = parts
        .iter()
        .take(if deep { 2 } else { 4 })
        .map(|part| (*part).clone())
        .collect();
    let mut made = position(&flat, context)?;
    if let (true, Some(depth), Some(made)) = (deep, parts.last(), made.as_array_mut()) {
        made.push(json!(px(std::slice::from_ref(*depth), context)?));
    }
    Ok(made)
}

fn rotate(value: &[Token], context: &Context) -> Outcome<Json> {
    let mut parts: Vec<Token> = words(value).into_iter().cloned().collect();
    let turn = |part: &Token| angle(std::slice::from_ref(part), context).ok();
    let at = parts
        .iter()
        .position(|part| !matches!(part, Token::Number(_)) && turn(part).is_some());
    let turned = at.and_then(|at| turn(&parts.remove(at)));
    let turned = turned.ok_or_else(|| format!("no angle, as in 45deg, {UNWRITTEN}"))?;
    if let Some(second) = parts
        .iter()
        .position(|part| turn(part).is_some() && parts.len() < 3)
    {
        return Err(misplaced(&parts[second..=second]));
    }
    let axis = match parts.as_slice() {
        [] => [0.0, 0.0, 1.0],
        [Token::Ident(axis)] => match axis.as_str() {
            "x" => [1.0, 0.0, 0.0],
            "y" => [0.0, 1.0, 0.0],
            "z" => [0.0, 0.0, 1.0],
            _ => return Err("an axis is x, y or z".into()),
        },
        axis => match numbers(axis, context)?.as_slice() {
            [x, y, z] => [*x, *y, *z],
            _ => return Err("it takes an angle, or an axis and an angle".into()),
        },
    };
    Ok(json!([["rotate", axis[0], axis[1], axis[2], turned]]))
}

const FUNCTIONS: &str = "translate(), scale(), rotate(), skew(), matrix(), perspective() and their X, Y, Z and 3d forms";

fn transform(value: &[Token], context: &Context) -> Outcome<Vec<Json>> {
    let steps = functions(value, FUNCTIONS)?.into_iter();
    steps
        .map(|(name, args)| step(name, args, context))
        .collect()
}

fn step(name: &str, args: &[Token], context: &Context) -> Outcome<Json> {
    let most = match name {
        "translate" | "skew" | "scale" => 2,
        "translate3d" | "scale3d" => 3,
        "rotate3d" => 4,
        "matrix" => 6,
        "matrix3d" => 16,
        _ => 1,
    };
    let parts = arguments(args, most)?;
    let at = |index: usize| {
        let part = parts.get(index).copied();
        part.ok_or_else(|| format!("{name}() {MISSING}"))
    };
    let length = |index: usize| Ok::<_, String>(expression(at(index)?, true, context)?.json());
    let turn = |index: usize| angle(at(index)?, context);
    Ok(match name {
        "translate" => {
            let y = if parts.len() > 1 {
                length(1)?
            } else {
                json!(0)
            };
            json!(["translate", length(0)?, y, 0])
        }
        "translatex" => json!(["translate", length(0)?, 0, 0]),
        "translatey" => json!(["translate", 0, length(0)?, 0]),
        "translatez" => json!(["translate", 0, 0, length(0)?]),
        "translate3d" => json!(["translate", length(0)?, length(1)?, length(2)?]),
        "rotate" | "rotatez" => json!(["rotate", 0, 0, 1, turn(0)?]),
        "rotatex" => json!(["rotate", 1, 0, 0, turn(0)?]),
        "rotatey" => json!(["rotate", 0, 1, 0, turn(0)?]),
        "rotate3d" => {
            let last = args.iter().rposition(|token| *token == Token::Comma);
            let axis = numbers(&args[..last.unwrap_or(0)], context)?;
            let [x, y, z] = axis.as_slice() else {
                return Err("rotate3d() takes x, y, z and an angle".into());
            };
            json!(["rotate", x, y, z, turn(3)?])
        }
        "skew" => {
            let y = if parts.len() > 1 { turn(1)? } else { 0.0 };
            json!(["skew", turn(0)?, y])
        }
        "skewx" => json!(["skew", turn(0)?, 0]),
        "skewy" => json!(["skew", 0, turn(0)?]),
        "perspective" => json!(["perspective", px(at(0)?, context)?.max(1.0)]),
        _ => return scale_or_matrix(name, args, context),
    })
}

fn scale_or_matrix(name: &str, args: &[Token], context: &Context) -> Outcome<Json> {
    const NAMES: [&str; 7] = [
        "scale", "scalex", "scaley", "scalez", "scale3d", "matrix", "matrix3d",
    ];
    if !NAMES.contains(&name) {
        return Err(format!("{name}() is not one of {FUNCTIONS}"));
    }
    Ok(match (name, numbers(args, context)?.as_slice()) {
        ("scale", [x]) => json!(["scale", x, x, 1]),
        ("scale", [x, y]) => json!(["scale", x, y, 1]),
        ("scalex", [x]) => json!(["scale", x, 1, 1]),
        ("scaley", [y]) => json!(["scale", 1, y, 1]),
        ("scalez", [z]) => json!(["scale", 1, 1, z]),
        ("scale3d", [x, y, z]) => json!(["scale", x, y, z]),
        ("matrix", [a, b, c, d, e, f]) => {
            json!([
                "matrix",
                a,
                b,
                0,
                0,
                c,
                d,
                0,
                0,
                0,
                0,
                1,
                0,
                e * context.zoom,
                f * context.zoom,
                0,
                1
            ])
        }
        ("matrix3d", all) if all.len() == 16 => {
            let head = std::iter::once(json!("matrix"));
            let zoomed = all.iter().enumerate().map(|(at, value)| match at {
                12..=14 => json!(value * context.zoom),
                3 | 7 | 11 => json!(value / context.zoom),
                _ => json!(value),
            });
            json!(head.chain(zoomed).collect::<Vec<_>>())
        }
        _ => return Err(format!("{name}() {MISSING}")),
    })
}
