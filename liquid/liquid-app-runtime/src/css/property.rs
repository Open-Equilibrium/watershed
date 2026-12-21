use super::colour;
use super::paint;
use super::tokens::{Token, print, split, trimmed, words};
use super::value::{Context, Expr, Quantity, evaluate};
use crate::MAX_GRID_LINES;
use serde_json::{Value as Json, json};

pub type Props = Vec<(&'static str, Json)>;
type Outcome<T = ()> = Result<T, String>;

const PERCENT: u8 = 1;
const NEGATIVE: u8 = 2;

pub const INHERITED: &[&str] = &[
    "color",
    "font-family",
    "font-size",
    "font-style",
    "font-weight",
    "font-variant-numeric",
    "font-variant-caps",
    "font-feature-settings",
    "font-variation-settings",
    "line-height",
    "letter-spacing",
    "word-spacing",
    "text-align",
    "text-transform",
    "text-shadow",
    "white-space",
    "overflow-wrap",
    "word-break",
    "visibility",
    "cursor",
    "pointer-events",
    "list-style-type",
    "caret-color",
    "accent-color",
    "fill",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-dasharray",
    "stroke-dashoffset",
    "fill-opacity",
    "stroke-opacity",
    "fill-rule",
    "text-anchor",
    "stop-color-inherit",
];

const KEYWORDS: &[(&str, &str)] = &[
    (
        "display",
        "none block inline inline-block flex inline-flex grid inline-grid flow-root contents list-item",
    ),
    ("position", "static relative absolute fixed sticky"),
    ("box-sizing", "content-box border-box"),
    ("overflow-x", "visible hidden clip auto scroll"),
    ("overflow-y", "visible hidden clip auto scroll"),
    ("flex-direction", "row row-reverse column column-reverse"),
    ("flex-wrap", "nowrap wrap wrap-reverse"),
    (
        "justify-content",
        "normal start end left right flex-start flex-end center stretch space-between space-around space-evenly",
    ),
    (
        "align-content",
        "normal start end flex-start flex-end center stretch space-between space-around space-evenly",
    ),
    (
        "align-items",
        "normal start end self-start self-end flex-start flex-end center baseline stretch",
    ),
    (
        "justify-items",
        "normal start end left right self-start self-end flex-start flex-end center baseline stretch",
    ),
    (
        "align-self",
        "auto normal start end self-start self-end flex-start flex-end center baseline stretch",
    ),
    (
        "justify-self",
        "auto normal start end left right self-start self-end flex-start flex-end center baseline stretch",
    ),
    ("border-top-style", "none hidden solid dashed dotted double"),
    (
        "border-right-style",
        "none hidden solid dashed dotted double",
    ),
    (
        "border-bottom-style",
        "none hidden solid dashed dotted double",
    ),
    (
        "border-left-style",
        "none hidden solid dashed dotted double",
    ),
    ("outline-style", "none solid dashed dotted double auto"),
    ("font-style", "normal italic oblique"),
    (
        "font-variant-numeric",
        "normal tabular-nums lining-nums oldstyle-nums proportional-nums slashed-zero",
    ),
    ("font-variant-caps", "normal small-caps"),
    ("text-align", "start end left right center justify"),
    ("text-transform", "none uppercase lowercase capitalize"),
    (
        "text-decoration-line",
        "none underline overline line-through",
    ),
    ("text-decoration-style", "solid double dotted dashed wavy"),
    ("text-overflow", "clip ellipsis"),
    ("white-space", "normal nowrap pre pre-wrap pre-line"),
    ("overflow-wrap", "normal break-word anywhere"),
    ("word-break", "normal break-word break-all"),
    ("visibility", "visible hidden"),
    ("pointer-events", "auto none"),
    (
        "cursor",
        "auto default pointer text move grab grabbing crosshair not-allowed wait progress help zoom-in zoom-out none ew-resize ns-resize col-resize row-resize",
    ),
    ("list-style-type", "none disc circle square decimal"),
    ("object-fit", "fill contain cover none scale-down"),
    (
        "mix-blend-mode",
        "normal multiply screen overlay darken lighten color-dodge color-burn hard-light soft-light difference exclusion hue saturation color luminosity plus-lighter",
    ),
    ("isolation", "auto isolate"),
    ("transform-style", "flat preserve-3d"),
    ("backface-visibility", "visible hidden"),
    ("scrollbar-width", "auto thin none"),
    (
        "vertical-align",
        "baseline middle top bottom text-top text-bottom sub super",
    ),
    ("stroke-linecap", "butt round square"),
    ("stroke-linejoin", "miter round bevel"),
    ("fill-rule", "nonzero evenodd"),
    ("text-anchor", "start middle end"),
    ("grid-auto-flow", "row column dense"),
    ("user-select", "none auto"),
    ("appearance", "none auto"),
];

const LENGTHS: &[(&str, u8, &str)] = &[
    ("width", PERCENT, "auto min-content max-content fit-content"),
    (
        "height",
        PERCENT,
        "auto min-content max-content fit-content",
    ),
    ("min-width", PERCENT, "auto"),
    ("min-height", PERCENT, "auto"),
    ("max-width", PERCENT, "none"),
    ("max-height", PERCENT, "none"),
    ("margin-top", PERCENT | NEGATIVE, "auto"),
    ("margin-right", PERCENT | NEGATIVE, "auto"),
    ("margin-bottom", PERCENT | NEGATIVE, "auto"),
    ("margin-left", PERCENT | NEGATIVE, "auto"),
    ("padding-top", PERCENT, ""),
    ("padding-right", PERCENT, ""),
    ("padding-bottom", PERCENT, ""),
    ("padding-left", PERCENT, ""),
    ("top", PERCENT | NEGATIVE, "auto"),
    ("right", PERCENT | NEGATIVE, "auto"),
    ("bottom", PERCENT | NEGATIVE, "auto"),
    ("left", PERCENT | NEGATIVE, "auto"),
    ("row-gap", PERCENT, "normal"),
    ("column-gap", PERCENT, "normal"),
    (
        "flex-basis",
        PERCENT,
        "auto content min-content max-content",
    ),
    ("border-top-width", 0, "thin medium thick"),
    ("border-right-width", 0, "thin medium thick"),
    ("border-bottom-width", 0, "thin medium thick"),
    ("border-left-width", 0, "thin medium thick"),
    ("outline-width", 0, "thin medium thick"),
    ("outline-offset", NEGATIVE, ""),
    ("letter-spacing", NEGATIVE, "normal"),
    ("word-spacing", NEGATIVE, "normal"),
    ("text-decoration-thickness", 0, "auto from-font"),
    ("text-underline-offset", NEGATIVE, "auto"),
    ("perspective", 0, "none"),
];

const COLOURS: &[&str] = &[
    "color",
    "background-color",
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
    "outline-color",
    "text-decoration-color",
    "caret-color",
    "accent-color",
    "fill",
    "stroke",
    "stop-color",
];

const NUMBERS: &[(&str, f64, f64)] = &[
    ("opacity", 0.0, 1.0),
    ("flex-grow", 0.0, 1e6),
    ("flex-shrink", 0.0, 1e6),
    ("order", -1e4, 1e4),
    ("z-index", -1e6, 1e6),
    ("fill-opacity", 0.0, 1.0),
    ("stroke-opacity", 0.0, 1.0),
    ("stop-opacity", 0.0, 1.0),
    ("line-clamp", 1.0, 1000.0),
];

const OTHERS: &[&str] = &[
    "margin",
    "padding",
    "inset",
    "gap",
    "overflow",
    "border",
    "border-width",
    "border-style",
    "border-color",
    "border-top",
    "border-right",
    "border-bottom",
    "border-left",
    "border-radius",
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-right-radius",
    "border-bottom-left-radius",
    "outline",
    "flex",
    "flex-flow",
    "place-items",
    "place-content",
    "place-self",
    "grid-template-columns",
    "grid-template-rows",
    "grid-template-areas",
    "grid-auto-columns",
    "grid-auto-rows",
    "grid-template",
    "grid-row",
    "grid-column",
    "grid-area",
    "grid-row-start",
    "grid-row-end",
    "grid-column-start",
    "grid-column-end",
    "aspect-ratio",
    "font",
    "font-family",
    "font-size",
    "font-weight",
    "line-height",
    "font-feature-settings",
    "font-variation-settings",
    "text-decoration",
    "text-shadow",
    "background",
    "background-image",
    "background-size",
    "background-position",
    "background-repeat",
    "background-clip",
    "background-blend-mode",
    "box-shadow",
    "filter",
    "backdrop-filter",
    "clip-path",
    "mask-image",
    "transform",
    "transform-origin",
    "perspective-origin",
    "translate",
    "rotate",
    "scale",
    "object-position",
    "list-style",
    "content",
    "transition",
    "transition-property",
    "transition-duration",
    "transition-timing-function",
    "transition-delay",
    "animation",
    "animation-name",
    "animation-duration",
    "animation-timing-function",
    "animation-delay",
    "animation-iteration-count",
    "animation-direction",
    "animation-fill-mode",
    "animation-play-state",
    "stroke-width",
    "stroke-dasharray",
    "stroke-dashoffset",
    "margin-inline",
    "margin-block",
    "padding-inline",
    "padding-block",
    "inset-inline",
    "inset-block",
];

const HINTS: &[(&str, &str)] = &[
    ("float", "use display: flex or grid"),
    ("clear", "use display: flex or grid"),
    ("columns", "use display: grid"),
    (
        "column-count",
        "use display: grid with grid-template-columns",
    ),
    (
        "column-width",
        "use display: grid with repeat(auto-fill, minmax(…, 1fr))",
    ),
    (
        "grid",
        "write grid-template-columns, grid-template-rows and grid-auto-flow",
    ),
    ("all", "set the properties you want to change"),
    ("table-layout", "use display: grid or the Table component"),
    (
        "border-collapse",
        "use display: grid with gap, or the Table component",
    ),
    ("border-spacing", "use display: grid with gap"),
    (
        "border-image",
        "use a gradient background behind an element with padding",
    ),
    (
        "border-image-source",
        "use a gradient background behind an element with padding",
    ),
    (
        "background-attachment",
        "Apps scroll inside their own box; leave it out",
    ),
    ("background-origin", "use padding or background-position"),
    ("mask", "use mask-image with a gradient, or clip-path"),
    ("mask-size", "only mask-image with a gradient is supported"),
    ("text-wrap", "break lines with <br /> or max-width"),
    ("text-indent", "use padding-left"),
    ("hyphens", "use overflow-wrap: break-word"),
    ("writing-mode", "use transform: rotate(90deg)"),
    ("direction", "text direction follows the text"),
    ("resize", "give the element a size"),
    ("touch-action", "leave it out"),
    ("scroll-behavior", "leave it out"),
    ("scroll-snap-type", "leave it out"),
    ("overscroll-behavior", "leave it out"),
    ("contain", "leave it out; Liquid bounds every App"),
    ("content-visibility", "leave it out"),
    (
        "container-type",
        "@media (min-width: …) measures the App's own width",
    ),
    (
        "container",
        "@media (min-width: …) measures the App's own width",
    ),
    ("animation-timeline", "use @keyframes with a duration"),
    ("transition-behavior", "leave it out"),
    ("offset-path", "use @keyframes with translate and rotate"),
    ("font-synthesis", "leave it out"),
    ("zoom", "use transform: scale()"),
    ("color-scheme", "use @media (prefers-color-scheme: dark)"),
    ("text-rendering", "leave it out"),
    ("-webkit-font-smoothing", "leave it out"),
    ("-moz-osx-font-smoothing", "leave it out"),
    ("-webkit-tap-highlight-color", "leave it out"),
    ("-webkit-overflow-scrolling", "leave it out"),
    ("src", "it belongs in @font-face"),
];

fn canonical(name: &str) -> &str {
    match name {
        "-webkit-background-clip" => "background-clip",
        "-webkit-backdrop-filter" => "backdrop-filter",
        "-webkit-line-clamp" => "line-clamp",
        "-webkit-user-select" => "user-select",
        "-webkit-appearance" => "appearance",
        "-webkit-mask-image" => "mask-image",
        "word-wrap" => "overflow-wrap",
        "grid-gap" => "gap",
        "grid-row-gap" => "row-gap",
        "grid-column-gap" => "column-gap",
        "inline-size" => "width",
        "block-size" => "height",
        "min-inline-size" => "min-width",
        "max-inline-size" => "max-width",
        "min-block-size" => "min-height",
        "max-block-size" => "max-height",
        "margin-inline-start" => "margin-left",
        "margin-inline-end" => "margin-right",
        "margin-block-start" => "margin-top",
        "margin-block-end" => "margin-bottom",
        "padding-inline-start" => "padding-left",
        "padding-inline-end" => "padding-right",
        "padding-block-start" => "padding-top",
        "padding-block-end" => "padding-bottom",
        "inset-inline-start" => "left",
        "inset-inline-end" => "right",
        "inset-block-start" => "top",
        "inset-block-end" => "bottom",
        "border-inline-start" => "border-left",
        "border-inline-end" => "border-right",
        "border-block-start" => "border-top",
        "border-block-end" => "border-bottom",
        "font-variant" => "font-variant-numeric",
        other => other,
    }
}

fn all_names() -> impl Iterator<Item = &'static str> {
    let listed = OTHERS.iter().chain(COLOURS).copied();
    listed
        .chain(KEYWORDS.iter().map(|(name, _)| *name))
        .chain(LENGTHS.iter().map(|(name, ..)| *name))
        .chain(NUMBERS.iter().map(|(name, ..)| *name))
}

pub fn known(name: &str) -> Option<&'static str> {
    all_names().find(|known| *known == name)
}

pub fn unknown(name: &str) -> String {
    if let Some((_, hint)) = HINTS.iter().find(|(known, _)| *known == name) {
        return format!("the property {name} is not supported; {hint}");
    }
    let nearest = all_names().min_by_key(|known| distance(known, name));
    match nearest.filter(|known| distance(known, name) <= 1 + name.len() / 4) {
        Some(near) => format!("the property {name} is not supported; did you mean {near}?"),
        None => {
            format!("the property {name} is not supported; AUTHORING.md lists the supported ones")
        }
    }
}

fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.bytes().enumerate() {
            let swap = corner + usize::from(x != y);
            corner = row[j + 1];
            row[j + 1] = swap.min(row[j] + 1).min(corner + 1);
        }
    }
    row[b.len()]
}

pub fn longhands(name: &str) -> Option<Vec<&'static str>> {
    let name = canonical(name);
    let starts = |prefix: &str| {
        all_names()
            .filter(|known| known.starts_with(prefix))
            .collect()
    };
    let list: Vec<&'static str> = match name {
        "background" => starts("background-"),
        "border" => all_names()
            .filter(|known| {
                known.starts_with("border-")
                    && ["-width", "-color"].iter().any(|end| known.ends_with(end))
                    && known.matches('-').count() == 2
            })
            .collect(),
        "border-color" => SIDES
            .iter()
            .filter_map(|side| known(&format!("border-{side}-color")))
            .collect(),
        "border-width" => SIDES
            .iter()
            .filter_map(|side| known(&format!("border-{side}-width")))
            .collect(),
        "border-radius" => all_names()
            .filter(|known| known.ends_with("-radius") && *known != "border-radius")
            .collect(),
        "margin" | "padding" => SIDES
            .iter()
            .filter_map(|side| known(&format!("{name}-{side}")))
            .collect(),
        "inset" => vec!["top", "right", "bottom", "left"],
        "gap" => vec!["row-gap", "column-gap"],
        "flex" => vec!["flex-grow", "flex-shrink", "flex-basis"],
        "outline" => vec!["outline-width", "outline-color", "outline-offset"],
        name => vec![known(name)?],
    };
    Some(list)
}

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

pub fn declare(name: &str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let value = trimmed(value);
    if value.is_empty() {
        return Err(format!("{name} has no value"));
    }
    let name = canonical(name);
    let found = declare_known(name, value, context, out);
    found.map_err(|message| match message.starts_with("the property") {
        true => message,
        false => format!("{name}: {} is not supported: {message}", print(value)),
    })
}

fn declare_known(name: &str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    if let Some((name, allowed)) = KEYWORDS.iter().find(|(known, _)| *known == name) {
        out.push((name, json!(keywords(name, value, allowed)?)));
        return Ok(());
    }
    if let Some((name, flags, allowed)) = LENGTHS.iter().find(|(known, ..)| *known == name) {
        out.push((name, length(value, *flags, allowed, context)?));
        return Ok(());
    }
    if let Some(name) = COLOURS.iter().find(|known| **known == name) {
        out.push((name, paint_colour(name, value, context)?));
        return Ok(());
    }
    if let Some((name, low, high)) = NUMBERS.iter().find(|(known, ..)| *known == name) {
        let auto = matches!(value, [Token::Ident(word)] if word == "auto" || word == "none");
        let json = match evaluate(value, context) {
            _ if auto && (*name == "z-index" || *name == "line-clamp") => json!("auto"),
            Ok(Quantity::Number(number)) => json!(number.clamp(*low, *high)),
            Ok(Quantity::Percent(share)) => json!((share / 100.0).clamp(*low, *high)),
            Ok(_) => return Err("it takes a plain number".into()),
            Err(error) => return Err(error),
        };
        out.push((name, json));
        return Ok(());
    }
    let Some(name) = OTHERS.iter().find(|known| **known == name) else {
        return Err(unknown(name));
    };
    other(name, value, context, out)
}

fn keywords(name: &str, value: &[Token], allowed: &str) -> Outcome<String> {
    let given = print(value).to_ascii_lowercase();
    let several = matches!(
        name,
        "text-decoration-line" | "grid-auto-flow" | "font-variant-numeric"
    );
    let given = match given.strip_prefix("safe ").or(given.strip_prefix("first ")) {
        Some(rest) if name.contains("align") || name.contains("justify") => rest.to_owned(),
        _ => given,
    };
    let fits = |word: &str| allowed.split(' ').any(|known| known == word);
    let fine = if several {
        given.split(' ').all(fits)
    } else {
        fits(&given)
    };
    if fine {
        return Ok(given);
    }
    let hint = match (name, given.as_str()) {
        ("display", "table" | "table-row" | "table-cell") => {
            "; for tables use display: grid or the Table component"
        }
        ("text-align", "-webkit-center") => "; use center",
        _ => "",
    };
    Err(format!("use one of {}{hint}", allowed.replace(' ', ", ")))
}

fn length(value: &[Token], flags: u8, allowed: &str, context: &Context) -> Outcome<Json> {
    if let [Token::Ident(word)] = value {
        return match word.as_str() {
            "thin" if allowed.contains("thin") => Ok(json!(1)),
            "medium" if allowed.contains("thin") => Ok(json!(3)),
            "thick" if allowed.contains("thin") => Ok(json!(5)),
            "normal" if allowed.contains("normal") => Ok(json!(0)),
            word if allowed.split(' ').any(|known| known == word) => Ok(json!(word)),
            _ => Err(format!(
                "use a length{}{}",
                if allowed.is_empty() {
                    ""
                } else {
                    " or one of "
                },
                allowed.replace(' ', ", ")
            )),
        };
    }
    let expr = expression(value, flags & PERCENT != 0, context)?;
    if flags & NEGATIVE == 0 && expr.plain().is_some_and(|px| px < 0.0) {
        return Err("it cannot be negative".into());
    }
    Ok(expr.json())
}

pub fn expression(value: &[Token], percent: bool, context: &Context) -> Outcome<Expr> {
    let quantity = evaluate(value, context)?;
    if !percent && matches!(quantity, Quantity::Percent(_)) {
        return Err("percentages do not work here; use px, em or rem".into());
    }
    match quantity {
        Quantity::Number(number) if number != 0.0 => {
            Err(format!("{number} needs a unit, for example {number}px"))
        }
        quantity => quantity.expr().ok_or_else(|| "a length is needed".into()),
    }
}

pub fn px(value: &[Token], context: &Context) -> Outcome<f64> {
    let expr = expression(value, false, context)?;
    expr.plain()
        .ok_or_else(|| "a plain length such as 12px is needed".into())
}

pub fn time(value: &[Token], context: &Context) -> Outcome<f64> {
    match evaluate(value, context)? {
        Quantity::Time(seconds) => Ok(seconds.clamp(-3600.0, 86_400.0)),
        Quantity::Number(0.0) => Ok(0.0),
        _ => Err("a time needs a unit, for example 0.3s or 300ms".into()),
    }
}

fn paint_colour(name: &str, value: &[Token], context: &Context) -> Outcome<Json> {
    if matches!(name, "fill" | "stroke") {
        match value {
            [Token::Ident(none)] if none == "none" => return Ok(json!("none")),
            [Token::Url(url)] => {
                let id = url
                    .strip_prefix('#')
                    .ok_or("url() here names a gradient, for example url(#sky)")?;
                return Ok(json!({"id": id}));
            }
            _ => {}
        }
    }
    if matches!(value, [Token::Ident(auto)] if auto == "auto" && matches!(name, "caret-color" | "accent-color"))
    {
        return Ok(json!("auto"));
    }
    let [token] = value else {
        return Err("it takes one colour".into());
    };
    Ok(json!(colour::hex(colour::parse(token, context)?)))
}

fn four(value: &[Token]) -> Outcome<[Vec<Token>; 4]> {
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
        _ => return Err("it takes one to four values".into()),
    })
}

fn other(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let one =
        |name: &str, value: &[Token], out: &mut Props| declare_known(name, value, context, out);
    match name {
        "margin" | "padding" | "border-width" | "border-style" | "border-color" => {
            for (side, part) in SIDES.iter().zip(four(value)?) {
                let full = match name.split_once('-') {
                    Some((border, what)) => format!("{border}-{side}-{what}"),
                    None => format!("{name}-{side}"),
                };
                one(&full, &part, out)?;
            }
        }
        "inset" => {
            for (side, part) in SIDES.iter().zip(four(value)?) {
                one(side, &part, out)?;
            }
        }
        "margin-inline" | "margin-block" | "padding-inline" | "padding-block" | "inset-inline"
        | "inset-block" => {
            let [first, second, ..] = four(value)?;
            let (what, axis) = name.split_once('-').unwrap_or((name, ""));
            let sides = if axis == "inline" {
                ["left", "right"]
            } else {
                ["top", "bottom"]
            };
            for (side, part) in sides.iter().zip([first, second]) {
                let full = if what == "inset" {
                    (*side).to_owned()
                } else {
                    format!("{what}-{side}")
                };
                one(&full, &part, out)?;
            }
        }
        "gap" | "overflow" => {
            let [first, second, ..] = four(value)?;
            let names = if name == "gap" {
                ["row-gap", "column-gap"]
            } else {
                ["overflow-x", "overflow-y"]
            };
            one(names[0], &first, out)?;
            one(names[1], &second, out)?;
        }
        "place-items" | "place-content" | "place-self" => {
            let [first, second, ..] = four(value)?;
            let what = name.trim_start_matches("place-");
            one(&format!("align-{what}"), &first, out)?;
            one(&format!("justify-{what}"), &second, out)?;
        }
        "border" | "border-top" | "border-right" | "border-bottom" | "border-left" | "outline" => {
            line(name, value, context, out)?;
        }
        "border-radius" => {
            let mut halves = value.splitn(2, |token| *token == Token::Delim('/'));
            let across = four(trimmed(halves.next().unwrap_or(value)))?;
            let down = halves
                .next()
                .map(|half| four(trimmed(half)))
                .transpose()?
                .unwrap_or(across.clone());
            let corners = [
                "border-top-left-radius",
                "border-top-right-radius",
                "border-bottom-right-radius",
                "border-bottom-left-radius",
            ];
            for ((corner, x), y) in corners.into_iter().zip(across).zip(down) {
                let pair = [
                    expression(&x, true, context)?.json(),
                    expression(&y, true, context)?.json(),
                ];
                out.push((corner, json!(pair)));
            }
        }
        "border-top-left-radius"
        | "border-top-right-radius"
        | "border-bottom-right-radius"
        | "border-bottom-left-radius" => {
            let [x, y, ..] = four(value)?;
            let pair = [
                expression(&x, true, context)?.json(),
                expression(&y, true, context)?.json(),
            ];
            out.push((name, json!(pair)));
        }
        "flex" => flex(value, context, out)?,
        "flex-flow" => {
            for word in words(value) {
                let word = [word.clone()];
                one("flex-direction", &word, out).or_else(|_| one("flex-wrap", &word, out))?;
            }
        }
        "grid-template-columns" | "grid-template-rows" => {
            out.push((name, template(value, context)?))
        }
        "grid-auto-columns" | "grid-auto-rows" => {
            let tracks: Outcome<Vec<Json>> = words(value)
                .into_iter()
                .map(|word| track(word, context))
                .collect();
            out.push((name, json!(tracks?)));
        }
        "grid-template" => {
            if value.iter().any(|token| matches!(token, Token::Text(_))) {
                return Err("write grid-template-areas, grid-template-rows and grid-template-columns separately".into());
            }
            let halves = split(value, &Token::Delim('/'));
            let [rows, columns] = halves.as_slice() else {
                return Err("it is <rows> / <columns>".into());
            };
            out.push(("grid-template-rows", template(rows, context)?));
            out.push(("grid-template-columns", template(columns, context)?));
        }
        "grid-template-areas" => {
            let rows: Outcome<Vec<Json>> = words(value)
                .into_iter()
                .map(|row| match row {
                    Token::Text(row) => Ok(json!(row.split_whitespace().collect::<Vec<_>>())),
                    Token::Ident(none) if none == "none" => Ok(json!([])),
                    _ => Err(
                        "it takes one quoted row per line, for example \"head head\" \"side main\""
                            .into(),
                    ),
                })
                .collect();
            out.push((name, json!(rows?)));
        }
        "grid-row" | "grid-column" => {
            let halves = split(value, &Token::Delim('/'));
            let start = placement(halves[0])?;
            let end = match halves.get(1) {
                Some(end) => placement(end)?,
                None if start.is_string() => start.clone(),
                None => json!("auto"),
            };
            let names = if name == "grid-row" {
                ["grid-row-start", "grid-row-end"]
            } else {
                ["grid-column-start", "grid-column-end"]
            };
            out.push((names[0], start));
            out.push((names[1], end));
        }
        "grid-area" => {
            let parts = split(value, &Token::Delim('/'));
            let parts: Vec<Json> = parts.into_iter().map(placement).collect::<Outcome<_>>()?;
            let fill = |index: usize, from: usize| {
                let named = parts.get(from).filter(|part| part.is_string()).cloned();
                parts.get(index).cloned().or(named).unwrap_or(json!("auto"))
            };
            out.push(("grid-row-start", fill(0, 0)));
            out.push(("grid-column-start", fill(1, 0)));
            out.push(("grid-row-end", fill(2, 0)));
            out.push((
                "grid-column-end",
                fill(3, if parts.len() > 1 { 1 } else { 0 }),
            ));
        }
        "grid-row-start" | "grid-row-end" | "grid-column-start" | "grid-column-end" => {
            out.push((name, placement(value)?))
        }
        "aspect-ratio" => {
            let parts: Vec<&[Token]> = split(value, &Token::Delim('/'));
            let mut numbers = Vec::new();
            for part in parts {
                match part {
                    [Token::Ident(auto)] if auto == "auto" => {}
                    part => match evaluate(part, context)? {
                        Quantity::Number(number) if number > 0.0 => numbers.push(number),
                        _ => return Err("it is a ratio such as 16 / 9".into()),
                    },
                }
            }
            match numbers.as_slice() {
                [] => out.push((name, json!("auto"))),
                [ratio] => out.push((name, json!(ratio))),
                [width, height, ..] => out.push((name, json!(width / height))),
            }
        }
        "font" => font(value, context, out)?,
        "font-family" => {
            let families = split(value, &Token::Comma)
                .into_iter()
                .map(|family| match family {
                    [Token::Text(family)] => family.clone(),
                    words => print(words),
                });
            out.push((name, json!(families.collect::<Vec<_>>())));
        }
        "font-size" => out.push((name, json!(font_size(value, context)?))),
        "font-weight" => {
            let weight = match value {
                [Token::Ident(word)] => match word.as_str() {
                    "normal" => 400.0,
                    "bold" => 700.0,
                    "bolder" => 700.0,
                    "lighter" => 300.0,
                    _ => return Err("use 100 to 900, normal or bold".into()),
                },
                value => match evaluate(value, context)? {
                    Quantity::Number(weight) => weight.clamp(1.0, 1000.0),
                    _ => return Err("use 100 to 900, normal or bold".into()),
                },
            };
            out.push((name, json!(weight)));
        }
        "line-height" => {
            let height = match value {
                [Token::Ident(word)] if word == "normal" => json!("normal"),
                value => match evaluate(value, context)? {
                    Quantity::Number(times) => json!(times.clamp(0.0, 100.0)),
                    Quantity::Percent(share) => json!({"px": share / 100.0 * context.em}),
                    Quantity::Length(expr) => {
                        json!({"px": expr.plain().ok_or("use a number or a length")?})
                    }
                    _ => return Err("use a number such as 1.4 or a length".into()),
                },
            };
            out.push((name, height));
        }
        "font-feature-settings" | "font-variation-settings" => {
            let mut settings = Vec::new();
            for part in split(value, &Token::Comma) {
                match words(part).as_slice() {
                    [Token::Text(tag)] if tag.len() == 4 => settings.push(json!([tag, 1])),
                    [Token::Text(tag), Token::Number(number)] if tag.len() == 4 => {
                        settings.push(json!([tag, number]))
                    }
                    [Token::Ident(word)] if word == "normal" => {}
                    _ => return Err(
                        "each entry is a four-letter tag and a number, for example \"wght\" 650"
                            .into(),
                    ),
                }
            }
            out.push((name, json!(settings)));
        }
        "text-decoration" => {
            let mut lines = Vec::new();
            for word in words(value) {
                let word = [word.clone()];
                if let Ok(line) = keywords(
                    "text-decoration-line",
                    &word,
                    KEYWORDS
                        .iter()
                        .find(|(name, _)| *name == "text-decoration-line")
                        .map_or("", |entry| entry.1),
                ) {
                    lines.push(line);
                } else if one("text-decoration-style", &word, out).is_err()
                    && one("text-decoration-thickness", &word, out).is_err()
                {
                    one("text-decoration-color", &word, out)?;
                }
            }
            out.push(("text-decoration-line", json!(lines.join(" "))));
        }
        "list-style" => {
            for word in words(value) {
                match word {
                    Token::Ident(place) if place == "inside" || place == "outside" => {}
                    word => one("list-style-type", std::slice::from_ref(word), out)?,
                }
            }
        }
        "content" => {
            let mut parts = Vec::new();
            for word in words(value) {
                match word {
                    Token::Text(text) => parts.push(json!(text)),
                    Token::Function(attr, args) if attr == "attr" => {
                        parts.push(json!({"attr": print(args)}))
                    }
                    Token::Ident(none) if none == "none" || none == "normal" => {
                        out.push((name, Json::Null));
                        return Ok(());
                    }
                    _ => return Err("it takes a quoted text or attr(name)".into()),
                }
            }
            out.push((name, json!(parts)));
        }
        "stroke-width" | "stroke-dashoffset" => {
            let width = match evaluate(value, context)? {
                Quantity::Number(width) => width,
                Quantity::Length(expr) => expr.plain().ok_or("use a number")?,
                _ => return Err("use a number".into()),
            };
            let least = if name == "stroke-width" { 0.0 } else { -1e4 };
            out.push((name, json!(width.clamp(least, 1e4))));
        }
        "stroke-dasharray" => {
            let mut dashes = Vec::new();
            for word in words(value)
                .into_iter()
                .filter(|word| **word != Token::Comma)
            {
                match word {
                    Token::Ident(none) if none == "none" => {}
                    word => match evaluate(std::slice::from_ref(word), context)? {
                        Quantity::Number(dash) => dashes.push(dash.max(0.0)),
                        Quantity::Length(expr) => {
                            dashes.push(expr.plain().ok_or("use numbers")?.max(0.0))
                        }
                        _ => return Err("use numbers".into()),
                    },
                }
            }
            if dashes.iter().sum::<f64>() < 0.1 {
                dashes.clear();
            }
            out.push((name, json!(dashes)));
        }
        _ => paint::declare(name, value, context, out)?,
    }
    Ok(())
}

fn line(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let (mut width, mut style, mut colour) =
        (json!(3), json!("none"), json!(colour::hex(context.colour)));
    for word in words(value) {
        let word = std::slice::from_ref(word);
        if let Ok(found) = keywords(
            "border-style",
            word,
            "none hidden solid dashed dotted double auto",
        ) {
            style = json!(found);
        } else if let Ok(found) = length(word, 0, "thin medium thick", context) {
            width = found;
        } else {
            colour = paint_colour("border-color", word, context).map_err(|_| {
                format!(
                    "{} is not a width, a style (solid, dashed, dotted, double) or a colour",
                    print(word)
                )
            })?;
        }
    }
    let sides: Vec<&str> = match name {
        "border" => SIDES
            .iter()
            .map(|side| known(&format!("border-{side}")).unwrap_or(""))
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

fn flex(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let (mut grow, mut shrink, mut basis) = (1.0, 1.0, json!(0));
    match value {
        [Token::Ident(word)] if word == "none" => (grow, shrink, basis) = (0.0, 0.0, json!("auto")),
        [Token::Ident(word)] if word == "auto" => basis = json!("auto"),
        [Token::Ident(word)] if word == "initial" => (grow, basis) = (0.0, json!("auto")),
        value => {
            let mut numbers = 0;
            for word in words(value) {
                match evaluate(std::slice::from_ref(word), context) {
                    Ok(Quantity::Number(number)) if numbers < 2 => {
                        if numbers == 0 {
                            grow = number;
                            if words(value).len() == 1 {
                                basis = json!([0, 0]);
                            }
                        } else {
                            shrink = number;
                        }
                        numbers += 1;
                    }
                    _ => {
                        basis =
                            length(std::slice::from_ref(word), PERCENT, "auto content", context)?
                    }
                }
            }
        }
    }
    if basis == json!([0, 0]) {
        basis = json!(0);
    }
    out.push(("flex-grow", json!(grow)));
    out.push(("flex-shrink", json!(shrink)));
    out.push(("flex-basis", basis));
    Ok(())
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
            "smaller" => context.em / 1.2,
            "larger" => context.em * 1.2,
            _ => return Err("use a length such as 15px or 1.2rem".into()),
        },
        value => match evaluate(value, context)? {
            Quantity::Percent(share) => share / 100.0 * context.em,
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
        if declare_known("font-style", word, context, &mut props).is_err() {
            declare_known("font-weight", word, context, &mut props)?;
        }
    }
    let size = font_size(std::slice::from_ref(tokens[at]), context)?;
    props.push(("font-size", json!(size)));
    let mut rest = at + 1;
    if tokens.get(rest) == Some(&&Token::Delim('/')) {
        let height = tokens.get(rest + 1).ok_or_else(bad)?;
        let inner = Context {
            em: size,
            ..context.clone()
        };
        declare_known(
            "line-height",
            std::slice::from_ref(*height),
            &inner,
            &mut props,
        )?;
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
    for (name, fallback) in [("font-style", json!("normal")), ("font-weight", json!(400))] {
        if !props.iter().any(|(set, _)| *set == name) {
            props.push((name, fallback));
        }
    }
    out.extend(props);
    Ok(())
}

fn placement(value: &[Token]) -> Outcome<Json> {
    let limit = MAX_GRID_LINES as f64;
    let whole = |number: f64| {
        if number.fract() == 0.0 && number != 0.0 && number.abs() <= limit {
            Ok(number as i64)
        } else {
            Err(format!(
                "a grid line is a whole number from 1 to {MAX_GRID_LINES}"
            ))
        }
    };
    match words(value).as_slice() {
        [Token::Ident(auto)] => Ok(json!(auto)),
        [Token::Number(line)] => Ok(json!(whole(*line)?)),
        [Token::Ident(span), Token::Number(count)] | [Token::Number(count), Token::Ident(span)]
            if span == "span" =>
        {
            Ok(json!({"span": whole(count.abs())?}))
        }
        _ => Err("use a line number, span <n>, an area name or auto".into()),
    }
}

fn track(token: &Token, context: &Context) -> Outcome<Json> {
    match token {
        Token::Ident(word) if matches!(word.as_str(), "auto" | "min-content" | "max-content") => {
            Ok(json!(word))
        }
        Token::Function(name, args) if name == "minmax" => {
            let both = split(args, &Token::Comma);
            let [[min], [max]] = both.as_slice() else {
                return Err("minmax() takes two sizes".into());
            };
            let min = track(min, context)?;
            if min.get("fr").is_some() {
                return Err("minmax() cannot start with fr; use minmax(0, 1fr)".into());
            }
            Ok(json!({"minmax": [min, track(max, context)?]}))
        }
        Token::Function(name, args) if name == "fit-content" => {
            Ok(json!({"fit": expression(trimmed(args), true, context)?.json()}))
        }
        token => match evaluate(std::slice::from_ref(token), context)? {
            Quantity::Share(share) if share >= 0.0 => Ok(json!({"fr": share})),
            quantity => {
                let expr = quantity
                    .expr()
                    .ok_or("a track is a length, a percentage, fr, auto or minmax()")?;
                Ok(expr.json())
            }
        },
    }
}

fn template(value: &[Token], context: &Context) -> Outcome<Json> {
    if matches!(value, [Token::Ident(none)] if none == "none") {
        return Ok(json!([]));
    }
    if value
        .iter()
        .any(|token| matches!(token, Token::Ident(sub) if sub == "subgrid" || sub == "masonry"))
    {
        return Err("give the inner grid its own tracks".into());
    }
    let (mut list, mut count) = (Vec::new(), 0);
    let names = |inner: &[Token]| {
        words(inner)
            .into_iter()
            .map(|name| json!({"line": name.to_string()}))
            .collect::<Vec<_>>()
    };
    for word in words(value) {
        match word {
            Token::Group('[', inner) => list.extend(names(inner)),
            Token::Function(repeat, args) if repeat == "repeat" => {
                let comma = args
                    .iter()
                    .position(|token| *token == Token::Comma)
                    .ok_or("repeat() is repeat(3, 1fr)")?;
                let tracks: Vec<Json> = words(&args[comma + 1..])
                    .into_iter()
                    .map(|word| track(word, context))
                    .collect::<Outcome<_>>()?;
                match trimmed(&args[..comma]) {
                    [Token::Number(times)] if times.fract() == 0.0 && *times >= 1.0 => {
                        let times = *times as usize;
                        count += times.saturating_mul(tracks.len());
                        if count <= MAX_GRID_LINES {
                            list.push(json!({"repeat": times, "tracks": tracks}));
                        }
                    }
                    [Token::Ident(fill)] if fill == "auto-fill" || fill == "auto-fit" => {
                        list.push(json!({"repeat": fill, "tracks": tracks}));
                    }
                    _ => return Err("repeat() takes a whole number, auto-fill or auto-fit".into()),
                }
            }
            word => {
                count += 1;
                list.push(track(word, context)?);
            }
        }
        if count > MAX_GRID_LINES {
            return Err(format!("a grid has at most {MAX_GRID_LINES} tracks"));
        }
    }
    Ok(json!(list))
}
