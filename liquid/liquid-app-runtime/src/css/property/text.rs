use super::names::{Row, built};
use super::{
    MISSING, Outcome, Props, apart, bounded, choice, declare_known, expression, is, keywords,
    misplaced, once,
};
use crate::css::font_face::{lean, stretch};
use crate::css::tokens::{Token, print, split, words};
use crate::css::value::{Context, Quantity, UNWRITTEN, evaluate};
use serde_json::{Value as Json, json};

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let json = match name {
        "font" => return font(value, context, out),
        "text-decoration" => return decoration(value, context, out),
        "text-emphasis" | "text-emphasis-style" => return emphasis(name, value, context, out),
        "text-emphasis-position" => match print(value).to_ascii_lowercase().as_str() {
            "over" | "right" | "over right" | "right over" => return Ok(()),
            _ => return Err("use the default position over right".into()),
        },
        "list-style" => return list_style(value, context, out),
        "font-variant" => return variant(value, context, out),
        "font-family" => families(value)?,
        "font-size" => {
            let (size, kind) = font_size(value, context)?;
            out.push(("font-size-kind", kind));
            json!(size)
        }
        "font-weight" => json!(weight(value, context)?),
        "font-style" => json!(lean(value, context)?),
        "font-stretch" => json!(stretch(value, context)?),
        "font-synthesis" => return synthesis(value, out),
        "line-height" => line_height(value, context)?,
        "font-size-kind" => return Err("set font-size".into()),
        "white-space" => return white_space(value, out),
        "vertical-align" => vertical_align(value, context)?,
        _ => settings(value)?,
    };
    out.push((name, json));
    Ok(())
}

fn families(value: &[Token]) -> Outcome<Json> {
    let families = split(value, &Token::Comma).into_iter();
    let families = families.map(|family| {
        let is_foreign = |word: &&Token| !matches!(word, Token::Ident(_) | Token::Space);
        match (family, family.iter().find(is_foreign)) {
            ([Token::Text(family)], _) => Ok(family.clone()),
            ([], _) => Err(MISSING.into()),
            (words, None) => Ok(print(words)),
            (_, Some(word)) => Err(misplaced(std::slice::from_ref(word))),
        }
    });
    Ok(json!(families.collect::<Outcome<Vec<_>>>()?))
}

fn synthesis(value: &[Token], out: &mut Props) -> Outcome {
    let given = words(value);
    apart(&given)?;
    let words: Vec<String> = given.iter().map(ToString::to_string).collect();
    let known = ["weight", "style", "small-caps", "position"];
    if words != ["none"] && !words.iter().all(|word| known.contains(&word.as_str())) {
        return Err("use none, or weight, style and small-caps".into());
    }
    for (word, name) in [
        ("weight", "font-synthesis-weight"),
        ("style", "font-synthesis-style"),
        ("small-caps", "font-synthesis-small-caps"),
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
            "bold" => Ok(700.0),
            "bolder" => Ok(match context.weight {
                weight if weight < 350.0 => 400.0,
                weight if weight < 550.0 => 700.0,
                weight => weight.max(900.0),
            }),
            "lighter" => Ok(match context.weight {
                weight if weight < 100.0 => weight,
                weight if weight < 550.0 => 100.0,
                weight if weight < 750.0 => 400.0,
                _ => 700.0,
            }),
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
        Quantity::Percent(share) => json!({"px": share / 100.0 * context.own.em}),
        Quantity::Length(expr) => json!({"px": expr.of(context.own.em)}),
        _ => return Err("use a number such as 1.4 or a length".into()),
    })
}

fn vertical_align(value: &[Token], context: &Context) -> Outcome<Json> {
    const WORDS: &str = "baseline middle top bottom text-top text-bottom sub super";
    match value {
        [Token::Ident(word)] if word == "middle" => Ok(json!({"middle": context.parent.ex / 2.0})),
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

fn emphasis(name: &str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let (mut fill, mut shape) = (None, None);
    let mut colour = name == "text-emphasis";
    const HINT: &str = "use dot, circle or sesame, or mark each letter with <ruby> and <rt>";
    for token in words(value) {
        let word = std::slice::from_ref(token);
        let text = token.to_string().to_ascii_lowercase();
        match text.as_str() {
            "filled" | "open" => once(&mut fill, text, word)?,
            "none" | "dot" | "circle" | "sesame" => once(&mut shape, text, word)?,
            _ if colour => {
                declare_known("text-emphasis-color", word, context, out).map_err(|_| HINT)?;
                colour = false;
            }
            _ => return Err(HINT.into()),
        }
    }
    if shape.as_deref() == Some("none") && fill.is_some() {
        return Err(misplaced(value));
    }
    let style = match (fill, shape) {
        (None, None) => "none".into(),
        (Some(fill), Some(shape)) => format!("{fill} {shape}"),
        (Some(style), None) | (None, Some(style)) => style,
    };
    out.push(("text-emphasis-style", json!(style)));
    Ok(())
}

fn decoration(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    const LINE: &str = "text-decoration-line";
    let allowed = built(LINE).map_or("", Row::words);
    let is_line = |word: &&Token| keywords(LINE, std::slice::from_ref(*word), allowed).is_ok();
    let (lines, rest): (Vec<_>, Vec<_>) = words(value).into_iter().partition(is_line);
    apart(&lines)?;
    let rest: Vec<Token> = rest.into_iter().cloned().collect();
    let names = [
        "text-decoration-style",
        "text-decoration-thickness",
        "text-decoration-color",
    ];
    each(&rest, &names, context, out)?;
    let lines: Vec<String> = lines.into_iter().map(ToString::to_string).collect();
    out.push((LINE, json!(lines.join(" ").to_ascii_lowercase())));
    Ok(())
}

fn list_style(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    if value.iter().any(|token| matches!(token, Token::Url(_))) {
        return Err("use list-style: none and give li::before a background-image".into());
    }
    let is_none = |word: &&Token| is(std::slice::from_ref(*word), "none");
    let (nones, rest): (Vec<_>, Vec<_>) = words(value).into_iter().partition(is_none);
    let rest: Vec<Token> = rest.into_iter().cloned().collect();
    each(
        &rest,
        &["list-style-type", "list-style-position"],
        context,
        out,
    )?;
    let typed = out.iter().any(|(name, _)| *name == "list-style-type");
    if let Some(one) = nones.get(if typed { 1 } else { 2 }) {
        return Err(misplaced(std::slice::from_ref(*one)));
    }
    if !typed && !nones.is_empty() {
        out.push(("list-style-type", json!("none")));
    }
    Ok(())
}

fn variant(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    const PARTS: [&str; 5] = [
        "font-variant-caps",
        "font-variant-numeric",
        "font-variant-ligatures",
        "font-variant-east-asian",
        "font-variant-emoji",
    ];
    if is(value, "normal") {
        return Ok(());
    }
    let mut lists: [Vec<String>; 5] = Default::default();
    for word in words(value) {
        let alone = std::slice::from_ref(word);
        let mut scratch = Props::new();
        let fits = |name: &&str| declare_known(name, alone, context, &mut scratch).is_ok();
        let at = PARTS.iter().position(fits);
        let at = at.ok_or_else(|| format!("{word} is not a variant Liquid knows"))?;
        lists[at].push(word.to_string());
        if at == 0 && lists[0].len() > 1 {
            return Err(misplaced(alone));
        }
    }
    apart(&words(value))?;
    for (name, words) in PARTS.into_iter().zip(lists) {
        if !words.is_empty() {
            out.push((name, json!(words.join(" "))));
        }
    }
    Ok(())
}

pub fn each(value: &[Token], names: &[&str], context: &Context, out: &mut Props) -> Outcome {
    let mut open: Vec<&str> = names.to_vec();
    for word in words(value) {
        let word = std::slice::from_ref(word);
        let read = |name: &&str| declare_known(name, word, context, &mut Props::new());
        let Some(at) = open.iter().position(|name| read(name).is_ok()) else {
            let problems: Option<Vec<String>> = names.iter().map(|name| read(name).err()).collect();
            let problem = problems.and_then(|mut all| all.pop());
            return Err(problem.unwrap_or_else(|| misplaced(word)));
        };
        declare_known(open.remove(at), word, context, out)?;
    }
    Ok(())
}

fn white_space(value: &[Token], out: &mut Props) -> Outcome {
    let (mut collapse, mut wrap) = (None, None);
    for word in words(value) {
        let alone = std::slice::from_ref(word);
        let (kept, broken) = match word.to_string().as_str() {
            "normal" => (Some("collapse"), Some("wrap")),
            "pre" => (Some("preserve"), Some("nowrap")),
            "pre-wrap" => (Some("preserve"), Some("wrap")),
            "pre-line" => (Some("preserve-breaks"), Some("wrap")),
            "nowrap" => (None, Some("nowrap")),
            "wrap" => (None, Some("wrap")),
            "collapse" => (Some("collapse"), None),
            "preserve" => (Some("preserve"), None),
            "preserve-breaks" => (Some("preserve-breaks"), None),
            _ => return Err("use normal, nowrap, pre, pre-wrap or pre-line".into()),
        };
        if let Some(kept) = kept {
            once(&mut collapse, kept, alone)?;
        }
        if let Some(broken) = broken {
            once(&mut wrap, broken, alone)?;
        }
    }
    out.push((
        "white-space-collapse",
        json!(collapse.unwrap_or("collapse")),
    ));
    out.push(("text-wrap-mode", json!(wrap.unwrap_or("wrap"))));
    Ok(())
}

const NAMED: [&str; 6] = [
    "caption",
    "icon",
    "menu",
    "message-box",
    "small-caption",
    "status-bar",
];
const MAX_FONT_SIZE: f64 = 1000.0;

fn font_size(value: &[Token], context: &Context) -> Outcome<(f64, Json)> {
    let relative = match context.sized {
        true => json!("set"),
        false => json!("part"),
    };
    let (size, kind) = match value {
        [Token::Ident(word)] => {
            let size = match word.as_str() {
                "xx-small" => 9.0,
                "x-small" => 10.0,
                "small" => 13.0,
                "medium" => 16.0,
                "large" => 18.0,
                "x-large" => 24.0,
                "xx-large" => 32.0,
                "xxx-large" => 48.0,
                "smaller" | "larger" => {
                    let times = if word == "larger" { 1.2 } else { 1.0 / 1.2 };
                    return Ok(((context.parent.em * times).min(MAX_FONT_SIZE), relative));
                }
                _ => return Err("use a length such as 15px or 1.2rem".into()),
            };
            (size * context.zoom, json!(size))
        }
        value => match evaluate(value, context)? {
            Quantity::Number(number) if number != 0.0 => {
                return Err(format!(
                    "{number} without a unit, as in {number}px, {UNWRITTEN}"
                ));
            }
            quantity => {
                let size = quantity.expr();
                let size = size.ok_or("use a length such as 15px or 1.2rem")?;
                let own = matches!(value, [Token::Percent(_)])
                    || matches!(value, [Token::Dimension(_, unit)] if matches!(unit.as_str(), "em" | "ex" | "ch" | "cap" | "ic"));
                let kind = if own { relative } else { json!("set") };
                (size.of(context.parent.em), kind)
            }
        },
    };
    Ok((size.clamp(0.0, MAX_FONT_SIZE), kind))
}

fn font(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let bad = || "it is <style> <weight> <size>/<line-height> <family>".to_owned();
    let tokens = words(value);
    let at = tokens
        .iter()
        .position(|token| {
            !matches!(token, Token::Number(size) if *size != 0.0)
                && font_size(std::slice::from_ref(token), context).is_ok()
        })
        .ok_or_else(|| match value {
            [Token::Ident(word)] if NAMED.contains(&word.as_str()) => bad(),
            _ => MISSING.into(),
        })?;
    let mut props = Props::new();
    let head: Vec<Token> = tokens[..at].iter().map(|word| (*word).clone()).collect();
    let is_normal = |word: &&Token| is(std::slice::from_ref(*word), "normal");
    let kept = head.iter().filter(|word| !is_normal(word));
    let kept: Vec<Token> = kept.flat_map(|word| [word.clone(), Token::Space]).collect();
    if let Some(word) = head.get(4) {
        return Err(misplaced(std::slice::from_ref(word)));
    }
    if head
        .iter()
        .any(|word| !matches!(word, Token::Ident(_) | Token::Number(_)))
    {
        return Err(bad());
    }
    let names = [
        "font-style",
        "font-weight",
        "font-variant-caps",
        "font-stretch",
    ];
    each(&kept, &names, context, &mut props)?;
    let size = std::slice::from_ref(tokens[at]);
    declare_known("font-size", size, context, &mut props)?;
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
        &value[start.ok_or(MISSING)?..],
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
