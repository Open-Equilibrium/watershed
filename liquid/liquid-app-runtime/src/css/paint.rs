use super::colour::{self, blend, hex};
use super::property::{Props, expression, longhands, px, time, unknown};
use super::tokens::{Token, print, split, trimmed, words};
use super::value::{Context, Expr, Quantity, evaluate};
use crate::{MAX_CSS_BLUR, MAX_CSS_LAYERS, MAX_CSS_STOPS};
use serde_json::{Value as Json, json};

type Outcome<T = ()> = Result<T, String>;

const BLENDS: &str = "normal multiply screen overlay darken lighten color-dodge color-burn hard-light soft-light difference exclusion hue saturation color luminosity";

fn layers<T>(value: &[Token], read: impl FnMut(&[Token]) -> Outcome<T>) -> Outcome<Vec<T>> {
    let parts = split(value, &Token::Comma);
    if parts.len() > MAX_CSS_LAYERS {
        return Err(format!("it has more than {MAX_CSS_LAYERS} layers"));
    }
    parts.into_iter().map(read).collect()
}

fn is(value: &[Token], word: &str) -> bool {
    matches!(value, [Token::Ident(found)] if found.eq_ignore_ascii_case(word))
}

fn choice(value: &[Token], allowed: &str) -> Outcome<Json> {
    let given = print(value);
    match allowed.split(' ').any(|known| known == given) {
        true => Ok(json!(given)),
        false => Err(format!("use one of {}", allowed.replace(' ', ", "))),
    }
}

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let json = match name {
        "background" => return background(value, context, out),
        "background-image" => json!(layers(value, |layer| image(layer, context))?),
        "mask-image" => {
            let mask = image(value, context)?;
            if mask.get("url").is_some() {
                return Err("a mask is a gradient; for a shape use clip-path".into());
            }
            mask
        }
        "background-size" => json!(layers(value, |layer| size(layer, context))?),
        "background-position" => json!(layers(value, |layer| position(layer, context))?),
        "background-repeat" => json!(layers(value, repeat)?),
        "background-clip" => json!(layers(value, |layer| choice(
            layer,
            "border-box padding-box content-box text"
        ))?),
        "background-blend-mode" => json!(layers(value, |layer| choice(layer, BLENDS))?),
        "box-shadow" if is(value, "none") => json!([]),
        "text-shadow" if is(value, "none") => json!([]),
        "box-shadow" => json!(layers(value, |layer| shadow(layer, context, true))?),
        "text-shadow" => json!(layers(value, |layer| shadow(layer, context, false))?),
        "filter" | "backdrop-filter" if is(value, "none") => json!([]),
        "filter" | "backdrop-filter" => json!(filters(value, context)?),
        "clip-path" => clip(value, context)?,
        "transform" => transform(value, context)?,
        "transform-origin" | "perspective-origin" | "object-position" => position(value, context)?,
        "translate" => match is(value, "none") {
            true => json!([]),
            false => {
                let parts = lengths(value, context)?;
                json!([[
                    "translate",
                    parts.first(),
                    parts.get(1).unwrap_or(&json!(0)),
                    parts.get(2).unwrap_or(&json!(0))
                ]])
            }
        },
        "rotate" => match is(value, "none") {
            true => json!([]),
            false => json!([["rotate", 0, 0, 1, angle(value, context)?]]),
        },
        "scale" => match is(value, "none") {
            true => json!([]),
            false => {
                let parts = numbers(value, context)?;
                let x = parts.first().copied().unwrap_or(1.0);
                json!([["scale", x, parts.get(1).copied().unwrap_or(x), 1]])
            }
        },
        "transition" => return transition(value, context, out),
        "animation" => return animation(value, context, out),
        "transition-property" => json!(layers(value, transitioned)?),
        "transition-duration" | "animation-duration" => {
            json!(layers(value, |layer| Ok(time(layer, context)?.max(0.0)))?)
        }
        "transition-delay" | "animation-delay" => {
            json!(layers(value, |layer| time(layer, context))?)
        }
        "transition-timing-function" | "animation-timing-function" => {
            json!(layers(value, |layer| ease(layer, context))?)
        }
        "animation-name" => json!(layers(value, animation_name)?),
        "animation-iteration-count" => json!(layers(value, |layer| count(layer, context))?),
        "animation-direction" => json!(layers(value, |layer| choice(layer, DIRECTIONS))?),
        "animation-fill-mode" => json!(layers(value, |layer| choice(layer, FILLS))?),
        "animation-play-state" => json!(layers(value, |layer| choice(layer, STATES))?),
        name => return Err(unknown(name)),
    };
    out.push((name, json));
    Ok(())
}

const DIRECTIONS: &str = "normal reverse alternate alternate-reverse";
const FILLS: &str = "none forwards backwards both";
const STATES: &str = "running paused";

fn background(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let parts = split(value, &Token::Comma);
    if parts.len() > MAX_CSS_LAYERS {
        return Err(format!("it has more than {MAX_CSS_LAYERS} layers"));
    }
    let (mut images, mut sizes, mut places) = (Vec::new(), Vec::new(), Vec::new());
    let (mut repeats, mut clips, mut base) = (Vec::new(), Vec::new(), json!("#00000000"));
    for (index, part) in parts.iter().enumerate() {
        let (mut picture, mut place, mut sized) = (Json::Null, Vec::new(), Vec::new());
        let (mut repeated, mut clipped, mut after) = (Vec::new(), json!("border-box"), false);
        for word in words(part) {
            let alone = std::slice::from_ref(word);
            match word {
                Token::Delim('/') => after = true,
                Token::Url(_) => picture = image(alone, context)?,
                Token::Function(name, _) if name.ends_with("gradient") => {
                    picture = image(alone, context)?
                }
                Token::Ident(name) if name == "none" => {}
                Token::Ident(name) if name.contains("repeat") || name == "round" => {
                    repeated.push(word.clone())
                }
                Token::Ident(name) if name.ends_with("-box") || name == "text" => {
                    clipped = json!(name)
                }
                Token::Ident(name) if name == "scroll" || name == "local" => {}
                Token::Ident(name) if name == "fixed" => {
                    return Err("fixed backgrounds do not work in Apps; leave fixed out".into());
                }
                Token::Ident(name) if matches!(name.as_str(), "cover" | "contain" | "auto") => {
                    sized.push(word.clone())
                }
                Token::Ident(name)
                    if matches!(
                        name.as_str(),
                        "left" | "right" | "top" | "bottom" | "center"
                    ) =>
                {
                    place.push(word.clone())
                }
                word if evaluate(alone, context).is_ok() => match after {
                    true => sized.push(word.clone()),
                    false => place.push(word.clone()),
                },
                word => {
                    if index + 1 < parts.len() {
                        return Err(format!("{word}: only the last layer can be a colour"));
                    }
                    base = json!(hex(colour::parse(word, context)?));
                }
            }
        }
        images.push(picture);
        sizes.push(if sized.is_empty() {
            json!("auto")
        } else {
            size(&sized, context)?
        });
        places.push(if place.is_empty() {
            json!([0, 0])
        } else {
            position(&place, context)?
        });
        repeats.push(if repeated.is_empty() {
            json!(["repeat", "repeat"])
        } else {
            repeat(&repeated)?
        });
        clips.push(clipped);
    }
    if images.iter().all(Json::is_null) {
        images.clear();
    }
    out.push(("background-color", base));
    out.push(("background-image", json!(images)));
    out.push(("background-size", json!(sizes)));
    out.push(("background-position", json!(places)));
    out.push(("background-repeat", json!(repeats)));
    out.push(("background-clip", json!(clips)));
    Ok(())
}

fn repeat(value: &[Token]) -> Outcome<Json> {
    let parts: Vec<String> = words(value).into_iter().map(Token::to_string).collect();
    let pair = match parts
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["repeat-x"] => ["repeat", "no-repeat"],
        ["repeat-y"] => ["no-repeat", "repeat"],
        [one @ ("repeat" | "no-repeat")] => [*one, *one],
        [x @ ("repeat" | "no-repeat"), y @ ("repeat" | "no-repeat")] => [*x, *y],
        _ => return Err("use repeat, no-repeat, repeat-x or repeat-y".into()),
    };
    Ok(json!(pair))
}

fn size(value: &[Token], context: &Context) -> Outcome<Json> {
    if is(value, "cover") || is(value, "contain") || is(value, "auto") {
        return Ok(json!(print(value)));
    }
    let parts = words(value);
    let side = |token: Option<&&Token>| match token {
        None => Ok(json!("auto")),
        Some(Token::Ident(auto)) if auto == "auto" => Ok(json!("auto")),
        Some(token) => {
            Ok::<_, String>(expression(std::slice::from_ref(*token), true, context)?.json())
        }
    };
    Ok(json!([side(parts.first())?, side(parts.get(1))?]))
}

pub fn position(value: &[Token], context: &Context) -> Outcome<Json> {
    let parts = words(value);
    let (mut x, mut y): (Option<Expr>, Option<Expr>) = (None, None);
    let mut index = 0;
    let share = |share: f64| Expr::Linear(0.0, share);
    while let Some(token) = parts.get(index) {
        index += 1;
        if let Token::Ident(word) = token {
            let offset = parts
                .get(index)
                .filter(|_| parts.len() > 2)
                .and_then(|next| expression(std::slice::from_ref(*next), true, context).ok());
            index += usize::from(offset.is_some());
            let far = |offset: Option<Expr>| match offset {
                Some(Expr::Linear(px, share)) => Expr::Linear(-px, 100.0 - share),
                _ => share(100.0),
            };
            match word.as_str() {
                "left" => x = Some(offset.unwrap_or(share(0.0))),
                "right" => x = Some(far(offset)),
                "top" => y = Some(offset.unwrap_or(share(0.0))),
                "bottom" => y = Some(far(offset)),
                "center"
                    if x.is_none()
                        && !matches!(parts.get(index), Some(Token::Ident(next)) if next == "left" || next == "right") =>
                {
                    x = Some(share(50.0))
                }
                "center" => y = Some(share(50.0)),
                _ => return Err("use left, right, top, bottom, center or lengths".into()),
            }
            continue;
        }
        let expr = expression(std::slice::from_ref(*token), true, context)?;
        match (x.is_none(), y.is_none()) {
            (true, _) => x = Some(expr),
            (false, true) => y = Some(expr),
            _ if parts.len() == 3 => {}
            _ => return Err("a position has two values".into()),
        }
    }
    let middle = share(50.0);
    Ok(json!([
        x.unwrap_or(middle.clone()).json(),
        y.unwrap_or(middle).json()
    ]))
}

pub fn asset(url: &str, context: &Context) -> Outcome<String> {
    let lower = url.trim().to_ascii_lowercase();
    if lower.contains("://")
        || lower.starts_with("//")
        || lower.starts_with("data:")
        || lower.starts_with('/')
    {
        return Err(format!(
            "url({url}): Apps have no internet access; use one of the App's own files, for example url(\"./photo.png\")"
        ));
    }
    let mut parts: Vec<&str> = context
        .folder
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    for part in url.trim().split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts
                    .pop()
                    .ok_or_else(|| format!("url({url}) leaves the App's files"))?;
            }
            part => parts.push(part),
        }
    }
    Ok(parts.join("/"))
}

fn image(value: &[Token], context: &Context) -> Outcome<Json> {
    match value {
        [Token::Ident(none)] if none == "none" => Ok(Json::Null),
        [Token::Url(url)] => Ok(json!({"url": asset(url, context)?})),
        [Token::Function(name, args)] if name.ends_with("gradient") => {
            gradient(name, args, context)
        }
        _ => Err(
            "use url(\"./file.png\"), linear-gradient(), radial-gradient() or conic-gradient()"
                .into(),
        ),
    }
}

fn angle(value: &[Token], context: &Context) -> Outcome<f64> {
    match evaluate(value, context)? {
        Quantity::Angle(degrees) => Ok(degrees),
        Quantity::Number(0.0) => Ok(0.0),
        _ => Err("an angle needs a unit, for example 45deg".into()),
    }
}

fn gradient(name: &str, args: &[Token], context: &Context) -> Outcome<Json> {
    let repeating = name.starts_with("repeating-");
    let kind = name
        .trim_start_matches("repeating-")
        .trim_start_matches("-webkit-")
        .trim_end_matches("-gradient");
    let mut parts = split(args, &Token::Comma);
    let mut space = "srgb".to_owned();
    let mut head: Vec<Token> = Vec::new();
    let first = parts.first().copied().unwrap_or(&[]);
    let starts_with_colour = words(first)
        .first()
        .is_some_and(|token| colour::parse(token, context).is_ok());
    if !starts_with_colour && !first.is_empty() {
        head = words(first).into_iter().cloned().collect();
        parts.remove(0);
        if let Some(at) = head
            .iter()
            .position(|token| *token == Token::Ident("in".into()))
        {
            if let Some(Token::Ident(named)) = head.get(at + 1) {
                space = named.clone();
            }
            head.drain(at..(at + 2).min(head.len()));
        }
    }
    let mut made = json!({"g": kind});
    if repeating {
        made["r"] = json!(true);
    }
    let at = head
        .iter()
        .position(|token| *token == Token::Ident("at".into()));
    let centre: Vec<Token> = at
        .map(|at| head.split_off(at).split_off(1))
        .unwrap_or_default();
    let spaced = |tokens: &[Token]| -> Vec<Token> {
        tokens
            .iter()
            .flat_map(|token| [token.clone(), Token::Space])
            .collect()
    };
    if kind != "linear" {
        made["at"] = if centre.is_empty() {
            json!([[0, 50], [0, 50]])
        } else {
            position(&spaced(&centre), context)?
        };
    }
    match kind {
        "linear" => match head.as_slice() {
            [] => made["a"] = json!(180),
            [Token::Ident(to), rest @ ..] if to == "to" => {
                let side = |word: &str| {
                    rest.iter()
                        .any(|token| matches!(token, Token::Ident(found) if found == word))
                };
                let x = i32::from(side("right")) - i32::from(side("left"));
                let y = i32::from(side("bottom")) - i32::from(side("top"));
                if (x, y) == (0, 0) {
                    return Err(
                        "a direction is to top, right, bottom or left, or two of them".into(),
                    );
                }
                made["to"] = json!([x, y]);
            }
            head => made["a"] = json!(angle(head, context)?),
        },
        "radial" => {
            let (mut shape, mut extent, mut sizes) =
                (None, "farthest-corner".to_owned(), Vec::new());
            for token in &head {
                match token {
                    Token::Ident(word) if word == "circle" || word == "ellipse" => {
                        shape = Some(word.clone())
                    }
                    Token::Ident(word) if word.ends_with("-side") || word.ends_with("-corner") => {
                        extent = word.clone()
                    }
                    token => {
                        sizes.push(expression(std::slice::from_ref(token), true, context)?.json())
                    }
                }
            }
            let circle =
                shape.as_deref() == Some("circle") || (shape.is_none() && sizes.len() == 1);
            made["circle"] = json!(circle);
            made["size"] = if sizes.is_empty() {
                json!(extent)
            } else {
                json!([sizes[0], sizes.last()])
            };
        }
        "conic" => {
            made["a"] = match head.as_slice() {
                [] => json!(0),
                [Token::Ident(from), degrees] if from == "from" => {
                    json!(angle(std::slice::from_ref(degrees), context)?)
                }
                _ => return Err("conic-gradient() starts with from <angle> at <position>".into()),
            };
        }
        _ => return Err("use linear-gradient(), radial-gradient() or conic-gradient()".into()),
    }
    made["s"] = json!(stops(&parts, kind == "conic", &space, context)?);
    Ok(made)
}

fn stops(parts: &[&[Token]], conic: bool, space: &str, context: &Context) -> Outcome<Vec<Json>> {
    let mut found: Vec<([f64; 4], Json)> = Vec::new();
    for part in parts {
        let tokens = words(part);
        let Some(first) = tokens.first() else {
            return Err("a colour stop is empty".into());
        };
        if evaluate(std::slice::from_ref(*first), context).is_ok() {
            return Err("a lone position between two stops is not supported; add a stop with the middle colour".into());
        }
        let colour = colour::parse(first, context)?;
        let mut places = Vec::new();
        for token in &tokens[1..] {
            places.push(match evaluate(std::slice::from_ref(*token), context)? {
                Quantity::Angle(degrees) if conic => json!([0, degrees / 3.6]),
                quantity => quantity
                    .expr()
                    .ok_or("a stop's position is a length or a percentage")?
                    .json(),
            });
        }
        if places.is_empty() {
            places.push(Json::Null);
        }
        found.extend(places.into_iter().map(|place| (colour, place)));
    }
    if found.len() < 2 {
        return Err("a gradient needs at least two colour stops".into());
    }
    if space != "srgb" {
        found = subdivided(found, space)?;
    }
    if found.len() > MAX_CSS_STOPS {
        return Err(format!("a gradient has at most {MAX_CSS_STOPS} stops"));
    }
    Ok(found
        .into_iter()
        .map(|(colour, place)| json!([hex(colour), place]))
        .collect())
}

fn subdivided(found: Vec<([f64; 4], Json)>, space: &str) -> Outcome<Vec<([f64; 4], Json)>> {
    let count = found.len();
    let mut places: Vec<Option<f64>> = Vec::new();
    for (_, place) in &found {
        places.push(match place {
            Json::Null => None,
            place => match place.as_array().map(Vec::as_slice) {
                Some([px, share]) if px.as_f64() == Some(0.0) => share.as_f64(),
                _ if place.as_f64() == Some(0.0) => Some(0.0),
                _ => return Err(format!("'in {space}' needs stops in percent")),
            },
        });
    }
    places[0].get_or_insert(0.0);
    places[count - 1].get_or_insert(100.0);
    for index in 1..count - 1 {
        if places[index].is_none() {
            let before = places[index - 1].unwrap_or(0.0);
            let ahead = (index..count)
                .find(|at| places[*at].is_some())
                .unwrap_or(count - 1);
            let after = places[ahead].unwrap_or(100.0);
            places[index] = Some(before + (after - before) / (ahead - index + 1) as f64);
        }
    }
    let mut made = Vec::new();
    for index in 0..count - 1 {
        let (from, to) = (
            places[index].unwrap_or(0.0),
            places[index + 1].unwrap_or(100.0),
        );
        for step in 0..8 {
            let share = f64::from(step) / 8.0;
            let mixed = blend(space, found[index].0, found[index + 1].0, share)?;
            made.push((mixed, json!([0, from + (to - from) * share])));
        }
    }
    made.push((found[count - 1].0, json!([0, places[count - 1]])));
    Ok(made)
}

fn blur(radius: f64) -> Outcome<f64> {
    if radius < 0.0 {
        return Err("a blur cannot be negative".into());
    }
    if radius > MAX_CSS_BLUR {
        return Err(format!("a blur is at most {MAX_CSS_BLUR}px"));
    }
    Ok(radius)
}

fn shadow(value: &[Token], context: &Context, box_shadow: bool) -> Outcome<Json> {
    let (mut sizes, mut colour, mut inset) = (Vec::new(), context.colour, false);
    for word in words(value) {
        let alone = std::slice::from_ref(word);
        if is(alone, "inset") && box_shadow {
            inset = true;
        } else if let Ok(size) = px(alone, context) {
            sizes.push(size);
        } else {
            colour = colour::parse(word, context)?;
        }
    }
    let most = if box_shadow { 4 } else { 3 };
    if !(2..=most).contains(&sizes.len()) {
        return Err(
            "a shadow is <x> <y> <blur> <colour>, for example 0 4px 12px rgb(0 0 0 / 30%)".into(),
        );
    }
    let blur = blur(sizes.get(2).copied().unwrap_or(0.0))?;
    let spread = sizes.get(3).copied().unwrap_or(0.0);
    Ok(json!([
        sizes[0],
        sizes[1],
        blur,
        spread,
        hex(colour),
        inset
    ]))
}

fn functions<'t>(value: &'t [Token], allowed: &str) -> Outcome<Vec<(&'t str, &'t [Token])>> {
    let mut found = Vec::new();
    for word in words(value) {
        match word {
            Token::Function(name, args) => found.push((name.as_str(), args.as_slice())),
            other => return Err(format!("{other} is not one of {allowed}")),
        }
    }
    if found.len() > MAX_CSS_LAYERS {
        return Err(format!("it has more than {MAX_CSS_LAYERS} functions"));
    }
    Ok(found)
}

const FILTERS: &str = "blur(), brightness(), contrast(), saturate(), grayscale(), sepia(), invert(), hue-rotate(), opacity(), drop-shadow()";

fn filters(value: &[Token], context: &Context) -> Outcome<Vec<Json>> {
    let mut list = Vec::new();
    for (name, args) in functions(value, FILTERS)? {
        list.push(match name {
            "blur" => json!([
                "blur",
                blur(if trimmed(args).is_empty() {
                    0.0
                } else {
                    px(args, context)?
                })?
            ]),
            "brightness" | "contrast" | "saturate" | "grayscale" | "sepia" | "invert"
            | "opacity" => {
                let amount = match evaluate(args, context) {
                    Ok(Quantity::Number(amount)) => amount,
                    Ok(Quantity::Percent(share)) => share / 100.0,
                    _ if trimmed(args).is_empty() => 1.0,
                    _ => return Err(format!("{name}() takes a number or a percentage")),
                };
                json!([name, amount.clamp(0.0, 100.0)])
            }
            "hue-rotate" => json!([name, angle(args, context)?]),
            "drop-shadow" => {
                let shadow = shadow(args, context, false)?;
                json!([name, shadow[0], shadow[1], shadow[2], shadow[4]])
            }
            other => return Err(format!("{other}() is not one of {FILTERS}")),
        });
    }
    Ok(list)
}

fn clip(value: &[Token], context: &Context) -> Outcome<Json> {
    if is(value, "none") {
        return Ok(Json::Null);
    }
    const SHAPES: &str = "inset(), circle(), ellipse(), polygon() or path()";
    let found = functions(value, SHAPES)?;
    let [(name, args)] = found.as_slice() else {
        return Err(format!("use one of {SHAPES}"));
    };
    let tokens = words(args);
    let at = tokens
        .iter()
        .position(|token| **token == Token::Ident("at".into()));
    let (sizes, centre) = tokens.split_at(at.unwrap_or(tokens.len()));
    let centre: Vec<Token> = centre
        .iter()
        .skip(1)
        .flat_map(|token| [(*token).clone(), Token::Space])
        .collect();
    let centre = if centre.is_empty() {
        json!([[0, 50], [0, 50]])
    } else {
        position(&centre, context)?
    };
    let radius = |index: usize| match sizes.get(index) {
        None => Ok(json!("closest-side")),
        Some(Token::Ident(side)) if side.ends_with("-side") => Ok(json!(side)),
        Some(token) => {
            Ok::<_, String>(expression(std::slice::from_ref(*token), true, context)?.json())
        }
    };
    Ok(match *name {
        "circle" => json!([
            "ellipse",
            radius(0)?,
            radius(0)?,
            centre[0],
            centre[1],
            true
        ]),
        "ellipse" => json!([
            "ellipse",
            radius(0)?,
            radius(1)?,
            centre[0],
            centre[1],
            false
        ]),
        "inset" => {
            let round = tokens
                .iter()
                .position(|token| **token == Token::Ident("round".into()));
            let (edges, corners) = tokens.split_at(round.unwrap_or(tokens.len()));
            let edge = |index: usize| {
                let pick = [index, index % 2, 0]
                    .into_iter()
                    .find(|at| *at < edges.len())
                    .ok_or("inset() needs a length")?;
                Ok::<_, String>(
                    expression(std::slice::from_ref(edges[pick]), true, context)?.json(),
                )
            };
            let corner = match corners.get(1) {
                Some(token) => expression(std::slice::from_ref(*token), true, context)?.json(),
                None => json!(0),
            };
            json!(["inset", edge(0)?, edge(1)?, edge(2)?, edge(3)?, corner])
        }
        "polygon" => {
            let mut points = Vec::new();
            for part in split(args, &Token::Comma) {
                match part {
                    [Token::Ident(rule)] if rule == "nonzero" || rule == "evenodd" => {}
                    part => {
                        let pair = lengths(part, context)?;
                        if pair.len() != 2 {
                            return Err(
                                "polygon() takes pairs, for example polygon(0 0, 100% 0, 50% 100%)"
                                    .into(),
                            );
                        }
                        points.push(json!(pair));
                    }
                }
            }
            json!(["polygon", points])
        }
        "path" => match tokens.last() {
            Some(Token::Text(d)) => json!(["path", d]),
            _ => return Err("path() takes a quoted SVG path".into()),
        },
        other => return Err(format!("{other}() is not one of {SHAPES}")),
    })
}

fn lengths(value: &[Token], context: &Context) -> Outcome<Vec<Json>> {
    let parts = words(value)
        .into_iter()
        .filter(|word| **word != Token::Comma);
    parts
        .map(|word| Ok(expression(std::slice::from_ref(word), true, context)?.json()))
        .collect()
}

fn numbers(value: &[Token], context: &Context) -> Outcome<Vec<f64>> {
    let parts = words(value)
        .into_iter()
        .filter(|word| **word != Token::Comma);
    parts
        .map(
            |word| match evaluate(std::slice::from_ref(word), context)? {
                Quantity::Number(number) => Ok(number),
                Quantity::Percent(share) => Ok(share / 100.0),
                _ => Err(format!("{word} is not a plain number")),
            },
        )
        .collect()
}

fn transform(value: &[Token], context: &Context) -> Outcome<Json> {
    if is(value, "none") {
        return Ok(json!([]));
    }
    const FUNCTIONS: &str = "translate(), scale(), rotate(), skew(), matrix(), perspective() and their X, Y, Z and 3d forms";
    let mut list = Vec::new();
    for (name, args) in functions(value, FUNCTIONS)? {
        let parts = split(args, &Token::Comma);
        let at = |index: usize| {
            parts
                .get(index)
                .copied()
                .ok_or_else(|| format!("{name}() needs more values"))
        };
        let length = |index: usize| Ok::<_, String>(expression(at(index)?, true, context)?.json());
        let turn = |index: usize| angle(at(index)?, context);
        list.push(match name {
            "translate" => json!([
                name,
                length(0)?,
                if parts.len() > 1 {
                    length(1)?
                } else {
                    json!(0)
                },
                0
            ]),
            "translatex" => json!(["translate", length(0)?, 0, 0]),
            "translatey" => json!(["translate", 0, length(0)?, 0]),
            "translatez" => json!(["translate", 0, 0, length(0)?]),
            "translate3d" => json!(["translate", length(0)?, length(1)?, length(2)?]),
            "rotate" | "rotatez" => json!(["rotate", 0, 0, 1, turn(0)?]),
            "rotatex" => json!(["rotate", 1, 0, 0, turn(0)?]),
            "rotatey" => json!(["rotate", 0, 1, 0, turn(0)?]),
            "rotate3d" => {
                let axis = numbers(
                    &args[..args
                        .iter()
                        .rposition(|token| *token == Token::Comma)
                        .unwrap_or(0)],
                    context,
                )?;
                let [x, y, z] = axis.as_slice() else {
                    return Err("rotate3d() takes x, y, z and an angle".into());
                };
                json!(["rotate", x, y, z, turn(3)?])
            }
            "skew" => json!([name, turn(0)?, if parts.len() > 1 { turn(1)? } else { 0.0 }]),
            "skewx" => json!(["skew", turn(0)?, 0]),
            "skewy" => json!(["skew", 0, turn(0)?]),
            "perspective" => json!([name, px(at(0)?, context)?.max(1.0)]),
            "scale" | "scalex" | "scaley" | "scalez" | "scale3d" | "matrix" | "matrix3d" => {
                let numbers = numbers(args, context)?;
                match (name, numbers.as_slice()) {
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
                        json!(
                            std::iter::once(json!("matrix"))
                                .chain(all.iter().map(|value| json!(value)))
                                .collect::<Vec<_>>()
                        )
                    }
                    _ => return Err(format!("{name}() has the wrong number of values")),
                }
            }
            other => return Err(format!("{other}() is not one of {FUNCTIONS}")),
        });
    }
    Ok(json!(list))
}

pub fn ease(value: &[Token], context: &Context) -> Outcome<Json> {
    Ok(match value {
        [Token::Ident(word)] => match word.as_str() {
            "ease" => json!(["cb", 0.25, 0.1, 0.25, 1]),
            "linear" => json!(["cb", 0, 0, 1, 1]),
            "ease-in" => json!(["cb", 0.42, 0, 1, 1]),
            "ease-out" => json!(["cb", 0, 0, 0.58, 1]),
            "ease-in-out" => json!(["cb", 0.42, 0, 0.58, 1]),
            "step-start" => json!(["steps", 1, "start"]),
            "step-end" => json!(["steps", 1, "end"]),
            _ => return Err("use ease, linear, ease-in, ease-out, ease-in-out, cubic-bezier(), steps() or linear()".into()),
        },
        [Token::Function(name, args)] if name == "cubic-bezier" => match numbers(args, context)?.as_slice() {
            [x1, y1, x2, y2] if (0.0..=1.0).contains(x1) && (0.0..=1.0).contains(x2) => json!(["cb", x1, y1, x2, y2]),
            _ => return Err("cubic-bezier() takes four numbers, the first and third from 0 to 1".into()),
        },
        [Token::Function(name, args)] if name == "steps" => {
            let parts = split(args, &Token::Comma);
            let count = match evaluate(parts[0], context)? {
                Quantity::Number(count) if count >= 1.0 => count.floor().min(1000.0),
                _ => return Err("steps() starts with a whole number".into()),
            };
            let edge = parts.get(1).map_or("end".to_owned(), |edge| print(edge));
            json!(["steps", count, if edge.contains("start") { "start" } else { "end" }])
        }
        [Token::Function(name, args)] if name == "linear" => {
            let mut points = Vec::new();
            for part in split(args, &Token::Comma) {
                let (mut output, mut input) = (0.0, Json::Null);
                for word in words(part) {
                    match evaluate(std::slice::from_ref(word), context)? {
                        Quantity::Number(number) => output = number,
                        Quantity::Percent(share) => input = json!(share / 100.0),
                        _ => return Err("linear() takes numbers with optional percentages".into()),
                    }
                }
                points.push(json!([output, input]));
            }
            json!(["linear", points])
        }
        _ => return Err("use ease, linear, ease-in, ease-out, ease-in-out, cubic-bezier(), steps() or linear()".into()),
    })
}

fn transitioned(value: &[Token]) -> Outcome<Json> {
    match value {
        [Token::Ident(all)] if all == "all" => Ok(json!("all")),
        [Token::Ident(none)] if none == "none" => Ok(json!([])),
        [Token::Ident(custom)] if custom.starts_with("--") => {
            Err("custom properties cannot be animated; name the property that uses it".into())
        }
        [Token::Ident(name)] => longhands(name)
            .map(|names| json!(names))
            .ok_or_else(|| unknown(name)),
        _ => Err("name one property for each entry".into()),
    }
}

fn transition(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let (mut names, mut durations, mut eases, mut delays) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    layers(value, |layer| {
        let (mut name, mut curve, mut times) =
            (json!("all"), json!(["cb", 0.25, 0.1, 0.25, 1]), Vec::new());
        for word in words(layer) {
            let alone = std::slice::from_ref(word);
            if let Ok(found) = time(alone, context) {
                times.push(found);
            } else if let Ok(found) = ease(alone, context) {
                curve = found;
            } else {
                name = transitioned(alone)?;
            }
        }
        names.push(name);
        eases.push(curve);
        durations.push(times.first().copied().unwrap_or(0.0).max(0.0));
        delays.push(times.get(1).copied().unwrap_or(0.0));
        Ok(())
    })?;
    out.push(("transition-property", json!(names)));
    out.push(("transition-duration", json!(durations)));
    out.push(("transition-timing-function", json!(eases)));
    out.push(("transition-delay", json!(delays)));
    Ok(())
}

fn animation_name(value: &[Token]) -> Outcome<Json> {
    match value {
        [Token::Ident(name)] | [Token::Text(name)] => Ok(json!(name)),
        _ => Err("it names a @keyframes rule".into()),
    }
}

fn count(value: &[Token], context: &Context) -> Outcome<Json> {
    if is(value, "infinite") {
        return Ok(json!(-1));
    }
    match evaluate(value, context)? {
        Quantity::Number(times) if times >= 0.0 => Ok(json!(times)),
        _ => Err("use a number or infinite".into()),
    }
}

fn animation(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let mut columns: [Vec<Json>; 8] = Default::default();
    layers(value, |layer| {
        let mut row = [
            json!("none"),
            json!(0),
            json!(["cb", 0.25, 0.1, 0.25, 1]),
            json!(0),
            json!(1),
            json!("normal"),
            json!("none"),
            json!("running"),
        ];
        let mut times = 0;
        for word in words(layer) {
            let alone = std::slice::from_ref(word);
            if let Ok(found) = time(alone, context).and_then(|found| match word {
                Token::Number(_) => Err(String::new()),
                _ => Ok(found),
            }) {
                row[if times == 0 { 1 } else { 3 }] = json!(found);
                times += 1;
            } else if let Ok(found) = ease(alone, context) {
                row[2] = found;
            } else if let Ok(found) = count(alone, context) {
                row[4] = found;
            } else if let Ok(found) = choice(alone, DIRECTIONS) {
                row[5] = found;
            } else if row[6] == "none" && choice(alone, FILLS).is_ok() && !is(alone, "none") {
                row[6] = choice(alone, FILLS)?;
            } else if let Ok(found) = choice(alone, STATES) {
                row[7] = found;
            } else {
                row[0] = animation_name(alone)?;
            }
        }
        for (column, value) in columns.iter_mut().zip(row) {
            column.push(value);
        }
        Ok(())
    })?;
    let names = [
        "animation-name",
        "animation-duration",
        "animation-timing-function",
        "animation-delay",
        "animation-iteration-count",
        "animation-direction",
        "animation-fill-mode",
        "animation-play-state",
    ];
    for (name, column) in names.into_iter().zip(columns) {
        out.push((name, json!(column)));
    }
    Ok(())
}
