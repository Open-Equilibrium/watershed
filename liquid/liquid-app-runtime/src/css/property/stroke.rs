use super::{Outcome, Props, bounded, longhands, misplaced, reference};
use crate::css::tokens::{Token, words};
use crate::css::value::{Context, Expr, Quantity, evaluate};
use serde_json::{Value as Json, json};

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    if name.starts_with("marker") {
        let marker = match value {
            [Token::Ident(none)] if none == "none" => json!("none"),
            [Token::Url(url)] => reference(url, "a <marker>, for example url(#tip)")?,
            _ => return Err("use none or url(#id) of a <marker>".into()),
        };
        let names = longhands(name).unwrap_or_default().into_iter();
        out.extend(names.map(|name| (name, marker.clone())));
        return Ok(());
    }
    if name != "stroke-dasharray" {
        let least = if name == "stroke-width" { 0.0 } else { -1e4 };
        out.push((name, units(value, least, context)?));
        return Ok(());
    }
    let mut dashes = Vec::new();
    for word in words(value) {
        match word {
            Token::Comma => {}
            Token::Ident(none) if none == "none" => match value {
                [_] => {}
                _ => return Err(misplaced(value)),
            },
            word => dashes.push(units(std::slice::from_ref(word), 0.0, context)?),
        }
    }
    let lengths = dashes.iter().map(|dash| dash.as_f64().unwrap_or(1.0));
    if lengths.sum::<f64>() < 0.1 {
        dashes.clear();
    }
    out.push((name, json!(bounded(dashes)?)));
    Ok(())
}

fn units(value: &[Token], least: f64, context: &Context) -> Outcome<Json> {
    let quantity = evaluate(value, context)?;
    let number = match &quantity {
        Quantity::Number(number) => Some(*number * context.zoom),
        _ => None,
    };
    let expr = quantity.expr();
    let number = number.or(expr.as_ref().and_then(Expr::plain));
    match (number, expr) {
        (Some(number), _) => Ok(json!(number.clamp(least, 1e4))),
        (None, Some(expr)) => Ok(expr.json()),
        _ => Err("use a number".into()),
    }
}
