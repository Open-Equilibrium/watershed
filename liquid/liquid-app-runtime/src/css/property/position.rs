use super::{Outcome, at_most, expression, misplaced};
use crate::css::tokens::{Token, words};
use crate::css::value::{Context, Expr};
use serde_json::{Value as Json, json};

struct Part<'t> {
    axis: Option<usize>,
    free: bool,
    at: Expr,
    word: &'t Token,
}

fn share(share: f64) -> Expr {
    Expr::Linear(0.0, share)
}

fn parts<'t>(value: &'t [Token], context: &Context) -> Outcome<Vec<Part<'t>>> {
    let words = words(value);
    let alone = words.len() < 3;
    let mut parts = Vec::new();
    let mut index = 0;
    while let Some(word) = words.get(index) {
        index += 1;
        let (axis, whole) = match word {
            Token::Ident(side) => match side.as_str() {
                "left" => (Some(0), 0.0),
                "right" => (Some(0), 100.0),
                "top" => (Some(1), 0.0),
                "bottom" => (Some(1), 100.0),
                "center" => (None, 50.0),
                _ => return Err("use left, right, top, bottom, center or lengths".into()),
            },
            word => {
                let at = expression(std::slice::from_ref(*word), true, context)?;
                if !alone {
                    return Err(misplaced(std::slice::from_ref(*word)));
                }
                let (axis, free) = (None, false);
                parts.push(Part {
                    axis,
                    free,
                    at,
                    word,
                });
                continue;
            }
        };
        let next = words.get(index).filter(|_| !alone && axis.is_some());
        let offset = next.filter(|next| !matches!(next, Token::Ident(_)));
        let at = match offset {
            None => share(whole),
            Some(offset) => {
                index += 1;
                let offset = expression(std::slice::from_ref(*offset), true, context)?;
                match whole > 0.0 {
                    true => share(whole).plus(offset.scale(-1.0)),
                    false => offset,
                }
            }
        };
        let free = true;
        parts.push(Part {
            axis,
            free,
            at,
            word,
        });
    }
    Ok(parts)
}

pub fn placed(value: &[Token], context: &Context) -> Outcome<Json> {
    at_most(value, 4)?;
    let mut parts = parts(value, context)?;
    let bad = |part: &Part| misplaced(std::slice::from_ref(part.word));
    if let Some(part) = parts.get(2) {
        return Err(bad(part));
    }
    if let [first, second] = parts.as_slice() {
        let fixed = !first.free || !second.free;
        let crossed = first.axis == Some(1) || second.axis == Some(0);
        if (fixed && crossed) || (first.axis.is_some() && first.axis == second.axis) {
            return Err(bad(second));
        }
        if crossed {
            parts.reverse();
        }
    }
    let lone = parts.len() == 1;
    if lone && parts[0].axis == Some(1) {
        return Ok(json!([share(50.0).json(), parts[0].at.json()]));
    }
    let mut both = parts.iter().map(|part| part.at.json());
    let (x, y) = (both.next(), both.next());
    let middle = || share(50.0).json();
    Ok(json!([x.unwrap_or_else(middle), y.unwrap_or_else(middle)]))
}

pub fn position(value: &[Token], context: &Context) -> Outcome<Json> {
    match words(value).as_slice() {
        [_, _, third] => Err(misplaced(std::slice::from_ref(*third))),
        _ => placed(value, context),
    }
}

pub fn centre(tokens: &[&Token], context: &Context) -> Outcome<Json> {
    if tokens.is_empty() {
        return Ok(json!([[0, 50], [0, 50]]));
    }
    let tokens: Vec<Token> = tokens.iter().map(|token| (*token).clone()).collect();
    position(&tokens, context)
}
