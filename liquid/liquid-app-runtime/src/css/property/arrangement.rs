use super::names::{PERCENT, SIDES};
use super::text::each;
use super::{MISSING, Outcome, Props, at_most, declare_known, length, misplaced, once};
use crate::css::tokens::{Token, print, split, words};
use crate::css::value::{Context, Quantity, evaluate};
use serde_json::json;

pub fn four(value: &[Token]) -> Outcome<[Vec<Token>; 4]> {
    let parts: Vec<Vec<Token>> = words(value)
        .into_iter()
        .map(|token| vec![token.clone()])
        .collect();
    let pick = |index: usize| parts[index].clone();
    Ok(match parts.len() {
        1 => [pick(0), pick(0), pick(0), pick(0)],
        2 => [pick(0), pick(1), pick(0), pick(1)],
        3 => [pick(0), pick(1), pick(2), pick(1)],
        4 => [pick(0), pick(1), pick(2), pick(3)],
        0 => return Err(MISSING.into()),
        _ => return Err(misplaced(&parts[4])),
    })
}

pub fn two(value: &[Token]) -> Outcome<[Vec<Token>; 2]> {
    at_most(value, 2)?;
    let [first, second, ..] = four(value)?;
    Ok([first, second])
}

const PANS: [&[&str]; 3] = [
    &["pan-x", "pan-left", "pan-right"],
    &["pan-y", "pan-up", "pan-down"],
    &["pinch-zoom"],
];

fn touch(value: &[Token]) -> Outcome<String> {
    let given = print(value).to_ascii_lowercase();
    if matches!(given.as_str(), "auto" | "none" | "manipulation") {
        return Ok(given);
    }
    let named: Vec<&str> = given.split(' ').collect();
    let of = |group: &[&str]| named.iter().filter(|word| group.contains(word)).count();
    let counts = PANS.map(of);
    if counts.iter().all(|count| *count <= 1) && counts.iter().sum::<usize>() == named.len() {
        return Ok(given);
    }
    Err(
        "use auto, none, manipulation, or pan-x pan-y pinch-zoom with one word for each axis"
            .into(),
    )
}

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let mut one = |name: &str, value: &[Token]| declare_known(name, value, context, out);
    match name {
        "margin" | "padding" => {
            for (side, part) in SIDES.iter().zip(four(value)?) {
                one(&format!("{name}-{side}"), &part)?;
            }
        }
        "inset" => {
            for (side, part) in SIDES.iter().zip(four(value)?) {
                one(side, &part)?;
            }
        }
        "margin-inline" | "margin-block" | "padding-inline" | "padding-block" | "inset-inline"
        | "inset-block" => {
            let [first, second] = two(value)?;
            let (what, axis) = name.split_once('-').unwrap_or((name, ""));
            let sides = match axis {
                "inline" => ["left", "right"],
                _ => ["top", "bottom"],
            };
            for (side, part) in sides.iter().zip([first, second]) {
                match what {
                    "inset" => one(side, &part)?,
                    what => one(&format!("{what}-{side}"), &part)?,
                }
            }
        }
        "touch-action" => out.push((name, json!(touch(value)?))),
        "gap" | "overflow" | "place-items" | "place-content" | "place-self" => {
            let names = match name {
                "gap" => ["row-gap", "column-gap"],
                "overflow" => ["overflow-x", "overflow-y"],
                "place-items" => ["align-items", "justify-items"],
                "place-content" => ["align-content", "justify-content"],
                _ => ["align-self", "justify-self"],
            };
            let [first, second] = two(value)?;
            one(names[0], &first)?;
            one(names[1], &second)?;
        }
        "flex-flow" => {
            each(value, &["flex-direction", "flex-wrap"], context, out)?;
        }
        "aspect-ratio" => out.push((name, ratio(value, context)?)),
        _ => flex(value, context, out)?,
    }
    Ok(())
}

fn ratio(value: &[Token], context: &Context) -> Outcome<serde_json::Value> {
    let mut numbers = Vec::new();
    for part in split(value, &Token::Delim('/')) {
        match part {
            [Token::Ident(auto)] if auto == "auto" => {}
            part => match evaluate(part, context)? {
                Quantity::Number(number) if number > 0.0 => numbers.push(number),
                _ => return Err("it is a ratio such as 16 / 9".into()),
            },
        }
        if numbers.len() > 2 {
            return Err(misplaced(part));
        }
    }
    Ok(match numbers.as_slice() {
        [] => json!("auto"),
        [ratio] => json!(ratio),
        [width, height, ..] => json!(width / height),
    })
}

const BASES: &str = "auto content";

fn flex(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let (mut grow, mut shrink, mut basis) = (1.0, 1.0, json!([0, 0]));
    match value {
        [Token::Ident(word)] if word == "none" => (grow, shrink, basis) = (0.0, 0.0, json!("auto")),
        [Token::Ident(word)] if word == "auto" => basis = json!("auto"),
        [Token::Ident(word)] if word == "initial" => (grow, basis) = (0.0, json!("auto")),
        value => {
            let (mut grows, mut shrinks, mut wide, mut near) = (None, None, None, false);
            for word in words(value) {
                let word = std::slice::from_ref(word);
                match evaluate(word, context) {
                    Ok(Quantity::Number(number)) if number >= 0.0 && grows.is_none() => {
                        grows = Some(number);
                        near = true;
                        continue;
                    }
                    Ok(Quantity::Number(number)) if number >= 0.0 && near => {
                        once(&mut shrinks, number, word)?;
                    }
                    Ok(Quantity::Number(number)) if number != 0.0 => return Err(misplaced(word)),
                    _ => once(&mut wide, length(word, PERCENT, BASES, context)?, word)?,
                }
                near = false;
            }
            (grow, shrink) = (grows.unwrap_or(1.0), shrinks.unwrap_or(1.0));
            basis = wide.unwrap_or(basis);
        }
    }
    out.push(("flex-grow", json!(grow)));
    out.push(("flex-shrink", json!(shrink)));
    out.push(("flex-basis", basis));
    Ok(())
}
