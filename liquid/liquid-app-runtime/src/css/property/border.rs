use super::arrangement::{four, two};
use super::border_image;
use super::names::{SIDES, known};
use super::{
    Outcome, Props, declare_known, expression, keywords, length, misplaced, once, paint_colour,
    whole_dots,
};
use crate::css::colour;
use crate::css::tokens::{Token, print, split, words};
use crate::css::value::{Context, Quantity, evaluate};
use serde_json::{Value as Json, json};

const CORNERS: [&str; 4] = [
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-right-radius",
    "border-bottom-left-radius",
];

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    match name {
        "border-width" | "border-style" | "border-color" => {
            let what = name.trim_start_matches("border-");
            for (side, part) in SIDES.iter().zip(four(value)?) {
                declare_known(&format!("border-{side}-{what}"), &part, context, out)?;
            }
            Ok(())
        }
        "border-block-width"
        | "border-block-style"
        | "border-block-color"
        | "border-inline-width"
        | "border-inline-style"
        | "border-inline-color" => {
            let what = name.rsplit('-').next().unwrap_or("");
            for (side, part) in ends(name).into_iter().zip(two(value)?) {
                declare_known(&format!("border-{side}-{what}"), &part, context, out)?;
            }
            Ok(())
        }
        "border-radius" => {
            out.extend(CORNERS.into_iter().zip(corners(value, context)?));
            Ok(())
        }
        "border-spacing" => {
            let parts = words(value);
            let (Some(across), Some(down), None) = (parts.first(), parts.last(), parts.get(2))
            else {
                return Err(misplaced(
                    parts.get(2).map_or(&[], |part| std::slice::from_ref(*part)),
                ));
            };
            let size = |part: &Token| length(std::slice::from_ref(part), 0, "", context);
            out.push((name, json!([size(across)?, size(down)?])));
            Ok(())
        }
        "columns" => {
            let (mut width, mut count) = (None, None);
            let mut open = 2;
            for word in words(value) {
                let word = std::slice::from_ref(word);
                open -= 1;
                let twice = match evaluate(word, context) {
                    Ok(Quantity::Number(many)) if many >= 1.0 => count.replace(json!(many)),
                    _ => match length(word, 0, "auto", context)? {
                        auto if auto == "auto" => None,
                        wide => width.replace(wide),
                    },
                };
                if twice.is_some() || open < 0 {
                    return Err(misplaced(word));
                }
            }
            let or_auto = |given: Option<Json>| given.unwrap_or(json!("auto"));
            let (width, count) = (or_auto(width), or_auto(count));
            out.extend([("column-width", width), ("column-count", count)]);
            Ok(())
        }
        corner if CORNERS.contains(&corner) => {
            let [x, y] = two(value)?;
            out.push((corner, radii(&x, &y, context)?));
            Ok(())
        }
        _ => line(name, value, context, out),
    }
}

pub fn corners(value: &[Token], context: &Context) -> Outcome<Vec<Json>> {
    let halves = split(value, &Token::Delim('/'));
    if let Some(more) = halves.get(2) {
        return Err(misplaced(more));
    }
    let across = four(halves[0])?;
    let down = halves.get(1).map(|half| four(half)).transpose()?;
    let down = down.unwrap_or_else(|| across.clone());
    let pairs = across.iter().zip(&down);
    pairs.map(|(x, y)| radii(x, y, context)).collect()
}

fn radii(x: &[Token], y: &[Token], context: &Context) -> Outcome<Json> {
    let radius = |value| Ok::<_, String>(expression(value, true, context)?.json());
    Ok(json!([radius(x)?, radius(y)?]))
}

fn ends(name: &str) -> [&'static str; 2] {
    match name.contains("block") {
        true => ["top", "bottom"],
        false => ["left", "right"],
    }
}

fn line(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let (mut width, mut style, mut colour) = (None, None, None);
    for word in words(value) {
        let word = std::slice::from_ref(word);
        if let Ok(found) = keywords(
            "border-style",
            word,
            "none hidden solid dashed dotted double groove ridge inset outset auto",
        ) {
            if found == "auto" && name != "outline" {
                return Err(misplaced(word));
            }
            once(&mut style, json!(found), word)?;
        } else if let Ok(found) = length(word, 0, "thin medium thick", context) {
            once(&mut width, whole_dots(found), word)?;
        } else {
            let found = paint_colour("border-color", word, context).map_err(|_| {
                format!(
                    "{} is not a width, a style (solid, dashed, dotted, double) or a colour",
                    print(word)
                )
            })?;
            once(&mut colour, found, word)?;
        }
    }
    let width = width.unwrap_or(json!(3));
    let style = style.unwrap_or(json!("none"));
    let colour = colour.unwrap_or(json!(colour::hex(context.colour)));
    if name == "border" {
        out.extend(border_image::PARTS.map(|part| (part, json!([]))));
    }
    let sides: Vec<&str> = match name {
        "border" => SIDES
            .iter()
            .map(|side| known(&format!("border-{side}")).unwrap_or(""))
            .collect(),
        "border-block" | "border-inline" => ends(name)
            .into_iter()
            .filter_map(|side| known(&format!("border-{side}")))
            .collect(),
        name => vec![name],
    };
    for side in sides {
        for (suffix, value) in [("width", &width), ("style", &style), ("color", &colour)] {
            if let Some(name) = known(&format!("{side}-{suffix}")) {
                out.push((name, value.clone()));
            }
        }
    }
    Ok(())
}
