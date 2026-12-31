use super::position::centre;
use super::{
    MISSING, Outcome, Props, angle, arguments, at_most, border, bounded, expression, is, layers,
    lengths, misplaced, once, px, reference,
};
use crate::css::colour::{self, hex};
use crate::css::tokens::{Token, split, trimmed, words};
use crate::css::value::{Context, Expr, Quantity, evaluate};
use crate::{MAX_CSS_BLUR, MAX_CSS_LAYERS};
use serde_json::{Value as Json, json};

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let json =
        match name {
            "clip-path" => clip(value, context)?,
            "shape-outside" => match value {
                _ if is(value, "none") => Json::Null,
                [Token::Function(name, args)]
                    if name == "circle" && matches!(trimmed(args), [Token::Percent(50.0)]) =>
                {
                    json!("circle")
                }
                _ => return Err(
                    "use circle(50%) on a single floating box, or place the text in its own box"
                        .into(),
                ),
            },
            _ if is(value, "none") => json!([]),
            "box-shadow" | "text-shadow" => {
                let outer = name == "box-shadow";
                json!(layers(value, |layer| shadow(layer, context, outer))?)
            }
            _ => json!(filters(value, context)?),
        };
    out.push((name, json));
    Ok(())
}

fn blur(radius: f64, context: &Context) -> Outcome<f64> {
    if radius < 0.0 {
        return Err("a blur cannot be negative".into());
    }
    if radius > MAX_CSS_BLUR * context.scale {
        return Err(format!("a blur is at most {MAX_CSS_BLUR}px"));
    }
    Ok(radius)
}

fn shadow(value: &[Token], context: &Context, box_shadow: bool) -> Outcome<Json> {
    let (mut sizes, mut colour, mut inset, mut near) = (Vec::new(), None, None, true);
    let most = if box_shadow { 4 } else { 3 };
    for word in words(value) {
        let alone = std::slice::from_ref(word);
        if let Ok(size) = px(alone, context) {
            if sizes.len() == most || !near {
                return Err(misplaced(alone));
            }
            sizes.push(size);
            continue;
        }
        near = sizes.is_empty();
        if is(alone, "inset") && box_shadow {
            once(&mut inset, true, alone)?;
        } else {
            once(&mut colour, colour::parse(word, context)?, alone)?;
        }
    }
    let (colour, inset) = (colour.unwrap_or(context.colour), inset.is_some());
    if sizes.len() < 2 {
        return Err(
            "a shadow is <x> <y> <blur> <colour>, for example 0 4px 12px rgb(0 0 0 / 30%)".into(),
        );
    }
    let blur = blur(sizes.get(2).copied().unwrap_or(0.0), context)?;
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

pub fn functions<'t>(value: &'t [Token], allowed: &str) -> Outcome<Vec<(&'t str, &'t [Token])>> {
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
    for word in words(value) {
        if let Token::Url(url) = word {
            list.push(named(url, "a <filter>, for example url(#soft)")?);
            continue;
        }
        let found = functions(std::slice::from_ref(word), FILTERS)?;
        let Some((name, args)) = found.first().copied() else {
            continue;
        };
        if name != "drop-shadow" {
            arguments(args, 1)?;
        }
        list.push(match name {
            "blur" => json!([
                "blur",
                blur(
                    if trimmed(args).is_empty() {
                        0.0
                    } else {
                        px(args, context)?
                    },
                    context
                )?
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
    if list.len() > MAX_CSS_LAYERS {
        return Err(format!("it has more than {MAX_CSS_LAYERS} functions"));
    }
    Ok(list)
}

fn named(url: &str, what: &str) -> Outcome<Json> {
    Ok(json!(["url", reference(url, what)?["id"]]))
}

const SHAPES: &str = "inset(), circle(), ellipse(), polygon(), path(), rect() or xywh()";
const BOXES: &str = "border-box padding-box content-box margin-box fill-box stroke-box view-box";

fn clip(value: &[Token], context: &Context) -> Outcome<Json> {
    if is(value, "none") {
        return Ok(Json::Null);
    }
    if let [Token::Url(url)] = value {
        return named(url, "a <clipPath>, for example url(#shape)");
    }
    let mut parts: Vec<Token> = words(value).into_iter().cloned().collect();
    let place = parts.iter().position(
        |part| matches!(part, Token::Ident(word) if BOXES.split(' ').any(|known| known == word)),
    );
    let place = place.map(|at| parts.remove(at).to_string());
    let place = place.unwrap_or_else(|| "border-box".into());
    let shape = match parts.is_empty() {
        true => json!(["inset", 0, 0, 0, 0, vec![json!([0, 0]); 4]]),
        false => {
            at_most(&parts, 1)?;
            shape(&parts, context)?
        }
    };
    Ok(match place.as_str() {
        "border-box" => shape,
        place => json!(["in", place, shape]),
    })
}

fn shape(value: &[Token], context: &Context) -> Outcome<Json> {
    let found = functions(value, SHAPES)?;
    let [(name, args)] = found.as_slice() else {
        return Err(format!("use one of {SHAPES}"));
    };
    let tokens = words(args);
    if let Some(Token::Ident(word)) = tokens.last()
        && (word == "at" || word == "round")
    {
        return Err(MISSING.into());
    }
    match *name {
        "circle" => ellipse(&tokens, [0, 0], context),
        "ellipse" => ellipse(&tokens, [0, 1], context),
        "inset" | "rect" | "xywh" => inset(name, &tokens, context),
        "polygon" => polygon(args, context),
        "path" => match tokens.last() {
            Some(Token::Text(d)) => {
                arguments(args, 2)?;
                Ok(json!(["path", d, rule(args), context.zoom]))
            }
            _ => Err("path() takes a quoted SVG path".into()),
        },
        other => Err(format!("{other}() is not one of {SHAPES}")),
    }
}

fn parted<'t>(tokens: &'t [&'t Token], word: &str) -> (&'t [&'t Token], &'t [&'t Token]) {
    let found = |token: &&Token| matches!(token, Token::Ident(name) if name == word);
    match tokens.iter().position(found) {
        Some(at) => (&tokens[..at], &tokens[at + 1..]),
        None => (tokens, &[]),
    }
}

fn ellipse(tokens: &[&Token], axes: [usize; 2], context: &Context) -> Outcome<Json> {
    let (sizes, middle) = parted(tokens, "at");
    let middle = centre(middle, context)?;
    let radius = |index: usize| match sizes.get(index) {
        None => Ok(json!("closest-side")),
        Some(Token::Ident(side)) if side.ends_with("-side") => Ok(json!(side)),
        Some(token) => {
            let radius = expression(std::slice::from_ref(*token), true, context)?;
            Ok::<_, String>(radius.json())
        }
    };
    let (x, y) = (radius(axes[0])?, radius(axes[1])?);
    let circle = axes[0] == axes[1];
    if let Some(size) = sizes.get(axes[1] + 1) {
        return Err(misplaced(std::slice::from_ref(*size)));
    }
    if !circle && sizes.len() == 1 {
        return Err(MISSING.into());
    }
    Ok(json!(["ellipse", x, y, middle[0], middle[1], circle]))
}

fn inset(name: &str, tokens: &[&Token], context: &Context) -> Outcome<Json> {
    let (edges, corners) = parted(tokens, "round");
    if let Some(edge) = edges.get(4) {
        return Err(misplaced(std::slice::from_ref(*edge)));
    }
    let read = |token: &Token| {
        let edge = expression(std::slice::from_ref(token), true, context)?;
        Ok::<_, String>(edge.json())
    };
    let edge = |index: usize| {
        let given = [index, index % 2, 0].into_iter();
        let token = given.filter_map(|at| edges.get(at)).next();
        read(token.ok_or("inset() needs a length")?)
    };
    let from = |whole: f64, parts: &[Expr]| {
        let parts = parts.iter().map(|part| part.clone().scale(-1.0));
        let whole = Expr::Linear(0.0, whole);
        parts.fold(whole, Expr::plus).json()
    };
    let size = |index: usize| match edges.get(index) {
        Some(Token::Ident(auto)) if auto == "auto" && name == "rect" => Ok(Expr::Linear(
            0.0,
            if index == 1 || index == 2 { 100.0 } else { 0.0 },
        )),
        Some(token) => expression(std::slice::from_ref(*token), true, context),
        None => Err(format!("{name}() takes four sizes")),
    };
    let edges = match name {
        "rect" => [
            size(0)?.json(),
            from(100.0, &[size(1)?]),
            from(100.0, &[size(2)?]),
            size(3)?.json(),
        ],
        "xywh" => {
            let [x, y, wide, tall] = [size(0)?, size(1)?, size(2)?, size(3)?];
            let right = from(100.0, &[x.clone(), wide]);
            let bottom = from(100.0, &[y.clone(), tall]);
            [y.json(), right, bottom, x.json()]
        }
        _ => [edge(0)?, edge(1)?, edge(2)?, edge(3)?],
    };
    let corners: Vec<Token> = corners.iter().map(|token| (*token).clone()).collect();
    let corners = match corners.is_empty() {
        true => vec![json!([0, 0]); 4],
        false => border::corners(&corners, context)?,
    };
    let [top, right, bottom, left] = edges;
    Ok(json!(["inset", top, right, bottom, left, corners]))
}

fn rule(args: &[Token]) -> &'static str {
    let first = split(args, &Token::Comma).into_iter().next();
    match first.is_some_and(|first| is(trimmed(first), "evenodd")) {
        true => "evenodd",
        false => "nonzero",
    }
}

fn polygon(args: &[Token], context: &Context) -> Outcome<Json> {
    let mut points = Vec::new();
    for (index, part) in split(args, &Token::Comma).into_iter().enumerate() {
        if is(part, "nonzero") || is(part, "evenodd") {
            match index {
                0 => continue,
                _ => return Err(misplaced(part)),
            }
        }
        at_most(part, 2)?;
        let pair = lengths(part, context)?;
        if pair.len() != 2 {
            return Err("polygon() takes pairs, for example polygon(0 0, 100% 0, 50% 100%)".into());
        }
        points.push(json!(pair));
    }
    Ok(json!(["polygon", bounded(points)?, rule(args)]))
}
