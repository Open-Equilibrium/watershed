use super::names::KEYWORDS;
use super::{Outcome, Props, bounded, choice, declare_known, expression, is, keywords};
use crate::css::font_face::{lean, stretch};
use crate::css::tokens::{Token, print, split, trimmed, words};
use crate::css::value::{Context, Quantity, evaluate};
use serde_json::{Value as Json, json};

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let json = match name {
        "font" => return font(value, context, out),
        "text-decoration" => return decoration(value, context, out),
        "list-style" => return list_style(value, context, out),
        "font-variant" => return variant(value, context, out),
        "font-family" => families(value),
        "font-size" => json!(font_size(value, context)?),
        "font-weight" => json!(weight(value, context)?),
        "font-style" => json!(lean(value, context)?),
        "font-stretch" => json!(stretch(value, context)?),
        "font-synthesis" => return synthesis(value, out),
        "line-height" => line_height(value, context)?,
        "content" => content(value)?,
        "vertical-align" => vertical_align(value, context)?,
        _ => settings(value)?,
    };
    out.push((name, json));
    Ok(())
}

fn families(value: &[Token]) -> Json {
    let families = split(value, &Token::Comma).into_iter();
    let families = families.map(|family| match family {
        [Token::Text(family)] => family.clone(),
        words => print(words),
    });
    json!(families.collect::<Vec<_>>())
}

fn synthesis(value: &[Token], out: &mut Props) -> Outcome {
    let words: Vec<String> = words(value).iter().map(ToString::to_string).collect();
    let known = ["weight", "style", "small-caps", "position"];
    if words != ["none"] && !words.iter().all(|word| known.contains(&word.as_str())) {
        return Err("use none, or weight, style and small-caps".into());
    }
    for (word, name) in [
        ("weight", "font-synthesis-weight"),
        ("style", "font-synthesis-style"),
    ] {
        let kept = words.iter().any(|given| given == word);
        out.push((name, json!(if kept { "auto" } else { "none" })));
    }
    Ok(())
}

fn weight(value: &[Token], context: &Context) -> Outcome<f64> {
    let bad = || Err("use 100 to 900, normal or bold".into());
    match value {
        [Token::Ident(word)] => match word.as_str() {
            "normal" => Ok(400.0),
            "bold" | "bolder" => Ok(700.0),
            "lighter" => Ok(300.0),
            _ => bad(),
        },
        value => match evaluate(value, context)? {
            Quantity::Number(weight) => Ok(weight.clamp(1.0, 1000.0)),
            _ => bad(),
        },
    }
}

fn line_height(value: &[Token], context: &Context) -> Outcome<Json> {
    if matches!(value, [Token::Ident(word)] if word == "normal") {
        return Ok(json!("normal"));
    }
    Ok(match evaluate(value, context)? {
        Quantity::Number(times) => json!(times.clamp(0.0, 100.0)),
        Quantity::Percent(share) => json!({"px": share / 100.0 * context.em}),
        Quantity::Length(expr) => json!({"px": expr.plain().ok_or("use a number or a length")?}),
        _ => return Err("use a number such as 1.4 or a length".into()),
    })
}

fn vertical_align(value: &[Token], context: &Context) -> Outcome<Json> {
    const WORDS: &str = "baseline middle top bottom text-top text-bottom sub super";
    match value {
        [Token::Ident(word)] if word == "middle" => Ok(json!({"middle": context.parent_ex / 2.0})),
        [Token::Ident(_)] => choice(value, WORDS),
        value => Ok(expression(value, true, context)?.json()),
    }
}

fn settings(value: &[Token]) -> Outcome<Json> {
    let mut settings = Vec::new();
    for part in split(value, &Token::Comma) {
        match words(part).as_slice() {
            [Token::Text(tag)] if tag.len() == 4 => settings.push(json!([tag, 1])),
            [Token::Text(tag), Token::Number(number)] if tag.len() == 4 => {
                settings.push(json!([tag, number]))
            }
            [Token::Ident(word)] if word == "normal" => {}
            _ => {
                return Err(
                    "each entry is a four-letter tag and a number, for example \"wght\" 650".into(),
                );
            }
        }
    }
    Ok(json!(bounded(settings)?))
}

fn decoration(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    const LINE: &str = "text-decoration-line";
    let allowed = KEYWORDS.iter().find(|(name, _)| *name == LINE);
    let allowed = allowed.map_or("", |entry| entry.1);
    let mut lines = Vec::new();
    for word in words(value) {
        let word = std::slice::from_ref(word);
        if let Ok(line) = keywords(LINE, word, allowed) {
            lines.push(line);
        } else if declare_known("text-decoration-style", word, context, out).is_err()
            && declare_known("text-decoration-thickness", word, context, out).is_err()
        {
            declare_known("text-decoration-color", word, context, out)?;
        }
    }
    out.push((LINE, json!(lines.join(" "))));
    Ok(())
}

fn list_style(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    each(
        value,
        &["list-style-type", "list-style-position"],
        context,
        out,
    )
}

fn variant(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let (caps, numbers): (Vec<Token>, Vec<Token>) = value
        .iter()
        .cloned()
        .partition(|token| matches!(token, Token::Ident(word) if word.ends_with("caps")));
    for (name, words) in [
        ("font-variant-caps", trimmed(&caps)),
        ("font-variant-numeric", trimmed(&numbers)),
    ] {
        if !words.is_empty() {
            declare_known(name, words, context, out)?;
        }
    }
    Ok(())
}

fn each(value: &[Token], names: &[&str], context: &Context, out: &mut Props) -> Outcome {
    for word in words(value) {
        let word = std::slice::from_ref(word);
        let mut found = Err(String::new());
        for name in names {
            found = declare_known(name, word, context, out);
            if found.is_ok() {
                break;
            }
        }
        found?;
    }
    Ok(())
}

fn content(value: &[Token]) -> Outcome<Json> {
    let mut parts = Vec::new();
    for word in words(value) {
        match word {
            Token::Text(text) => parts.push(json!(text)),
            Token::Function(attr, args) if attr == "attr" => {
                parts.push(json!({"attr": print(args)}))
            }
            Token::Ident(none) if none == "none" || none == "normal" => return Ok(Json::Null),
            _ => return Err("it takes a quoted text or attr(name)".into()),
        }
    }
    Ok(json!(parts))
}

fn font_size(value: &[Token], context: &Context) -> Outcome<f64> {
    let size = match value {
        [Token::Ident(word)] => match word.as_str() {
            "xx-small" => 9.0,
            "x-small" => 10.0,
            "small" => 13.0,
            "medium" => 16.0,
            "large" => 18.0,
            "x-large" => 24.0,
            "xx-large" => 32.0,
            "smaller" => context.parent / 1.2,
            "larger" => context.parent * 1.2,
            _ => return Err("use a length such as 15px or 1.2rem".into()),
        },
        value => match evaluate(value, context)? {
            Quantity::Percent(share) => share / 100.0 * context.parent,
            quantity => {
                let expr = quantity
                    .expr()
                    .ok_or("use a length such as 15px or 1.2rem")?;
                expr.plain().ok_or("percentages cannot be mixed in here")?
            }
        },
    };
    Ok(size.clamp(1.0, 1000.0))
}

fn font(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let bad = || "it is <style> <weight> <size>/<line-height> <family>".to_owned();
    let tokens = words(value);
    let at = tokens
        .iter()
        .position(|token| {
            !matches!(token, Token::Number(_))
                && font_size(std::slice::from_ref(token), context).is_ok()
        })
        .ok_or_else(bad)?;
    let mut props = Props::new();
    for word in &tokens[..at] {
        let word = std::slice::from_ref(*word);
        let named = matches!(word, [Token::Ident(_)]);
        let normal = is(word, "normal");
        if !normal
            && declare_known("font-style", word, context, &mut props).is_err()
            && declare_known("font-weight", word, context, &mut props).is_err()
            && declare_known("font-variant-caps", word, context, &mut props).is_err()
        {
            match named {
                true => declare_known("font-stretch", word, context, &mut props)?,
                false => return Err(bad()),
            }
        }
    }
    let size = font_size(std::slice::from_ref(tokens[at]), context)?;
    props.push(("font-size", json!(size)));
    let mut rest = at + 1;
    if tokens.get(rest) == Some(&&Token::Delim('/')) {
        let height = tokens.get(rest + 1).ok_or_else(bad)?;
        let height = std::slice::from_ref(*height);
        declare_known("line-height", height, context, &mut props)?;
        rest += 2;
    } else {
        props.push(("line-height", json!("normal")));
    }
    let start = value.iter().position(|token| {
        tokens
            .get(rest)
            .is_some_and(|first| std::ptr::eq(*first, token))
    });
    declare_known(
        "font-family",
        &value[start.ok_or_else(bad)?..],
        context,
        &mut props,
    )?;
    for (name, fallback) in [
        ("font-style", 0),
        ("font-weight", 400),
        ("font-stretch", 100),
    ] {
        if !props.iter().any(|(set, _)| *set == name) {
            props.push((name, json!(fallback)));
        }
    }
    out.extend(props);
    Ok(())
}
