use super::{Outcome, Props, bounded};
use crate::css::tokens::{Token, words};
use crate::css::value::{Context, Quantity, evaluate};
use serde_json::json;

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    if name != "stroke-dasharray" {
        let least = if name == "stroke-width" { 0.0 } else { -1e4 };
        out.push((name, json!(units(value, context)?.clamp(least, 1e4))));
        return Ok(());
    }
    let mut dashes = Vec::new();
    for word in words(value) {
        match word {
            Token::Comma => {}
            Token::Ident(none) if none == "none" => {}
            word => dashes.push(units(std::slice::from_ref(word), context)?.max(0.0)),
        }
    }
    if dashes.iter().sum::<f64>() < 0.1 {
        dashes.clear();
    }
    out.push((name, json!(bounded(dashes)?)));
    Ok(())
}

fn units(value: &[Token], context: &Context) -> Outcome<f64> {
    let number = match evaluate(value, context)? {
        Quantity::Number(number) => Some(number),
        Quantity::Length(expr) => expr.plain(),
        _ => None,
    };
    number.ok_or_else(|| "use a number".into())
}
