use super::arrangement::{four, two};
use super::names::SIDES;
use super::{Outcome, Props, declare_known};
use crate::css::tokens::{Token, words};
use crate::css::value::Context;
use serde_json::json;

const AXES: [&str; 5] = ["x", "y", "block", "inline", "both"];
const ALIGNS: [&str; 4] = ["none", "start", "end", "center"];

fn idents(value: &[Token]) -> Vec<&str> {
    let parts = words(value).into_iter();
    parts
        .map(|part| match part {
            Token::Ident(word) => word.as_str(),
            _ => "",
        })
        .collect()
}

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    match name {
        "scroll-snap-type" => {
            let text = match idents(value).as_slice() {
                ["none"] => "none".to_owned(),
                [axis] if AXES.contains(axis) => format!("{axis} proximity"),
                [axis, how @ ("mandatory" | "proximity")] if AXES.contains(axis) => {
                    format!("{axis} {how}")
                }
                _ => {
                    return Err(
                        "use none, or x, y, block, inline or both with mandatory or proximity"
                            .into(),
                    );
                }
            };
            out.push((name, json!(text)));
        }
        "scroll-snap-align" => {
            let given = idents(value);
            let ([block] | [block, _]) = given.as_slice() else {
                return Err("use one or two of none, start, end, center".into());
            };
            let inline = given.last().unwrap_or(block);
            if !ALIGNS.contains(block) || !ALIGNS.contains(inline) {
                return Err("use one or two of none, start, end, center".into());
            }
            out.push((name, json!(format!("{block} {inline}"))));
        }
        _ => {
            let pair = |prefix, sides: [&'static str; 2]| {
                Ok::<_, String>((prefix, sides.to_vec(), two(value)?.to_vec()))
            };
            let (prefix, sides, parts) =
                match (name.strip_suffix("-inline"), name.strip_suffix("-block")) {
                    (Some(prefix), _) => pair(prefix, ["left", "right"])?,
                    (_, Some(prefix)) => pair(prefix, ["top", "bottom"])?,
                    _ => (name, SIDES.to_vec(), four(value)?.to_vec()),
                };
            for (side, part) in sides.into_iter().zip(parts) {
                declare_known(&format!("{prefix}-{side}"), &part, context, out)?;
            }
        }
    }
    Ok(())
}
