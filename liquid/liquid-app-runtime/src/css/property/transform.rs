use super::effect::functions;
use super::position::position;
use super::{Outcome, Props, angle, expression, is, lengths, numbers, px};
use crate::css::tokens::{Token, split};
use crate::css::value::Context;
use serde_json::{Value as Json, json};

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let json = match name {
        "transform-origin" | "perspective-origin" | "object-position" => position(value, context)?,
        _ if is(value, "none") => json!([]),
        "translate" => {
            let parts = lengths(value, context)?;
            let part = |index| parts.get(index).cloned().unwrap_or(json!(0));
            json!([["translate", part(0), part(1), part(2)]])
        }
        "rotate" => json!([["rotate", 0, 0, 1, angle(value, context)?]]),
        "scale" => {
            let parts = numbers(value, context)?;
            let x = parts.first().copied().unwrap_or(1.0);
            json!([["scale", x, parts.get(1).copied().unwrap_or(x), 1]])
        }
        _ => json!(transform(value, context)?),
    };
    out.push((name, json));
    Ok(())
}

const FUNCTIONS: &str = "translate(), scale(), rotate(), skew(), matrix(), perspective() and their X, Y, Z and 3d forms";

fn transform(value: &[Token], context: &Context) -> Outcome<Vec<Json>> {
    let steps = functions(value, FUNCTIONS)?.into_iter();
    steps
        .map(|(name, args)| step(name, args, context))
        .collect()
}

fn step(name: &str, args: &[Token], context: &Context) -> Outcome<Json> {
    let parts = split(args, &Token::Comma);
    let at = |index: usize| {
        let part = parts.get(index).copied();
        part.ok_or_else(|| format!("{name}() needs more values"))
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
            json!(["matrix", a, b, 0, 0, c, d, 0, 0, 0, 0, 1, 0, e, f, 0, 1])
        }
        ("matrix3d", all) if all.len() == 16 => {
            let head = std::iter::once(json!("matrix"));
            json!(
                head.chain(all.iter().map(|value| json!(value)))
                    .collect::<Vec<_>>()
            )
        }
        _ => return Err(format!("{name}() has the wrong number of values")),
    })
}
