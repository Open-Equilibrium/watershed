use super::gradient::gradient;
use super::position::placed;
use super::{
    MISSING, Outcome, Props, at_most, choice, expression, is, layers, misplaced, once, reference,
};
use crate::css::assets;
use crate::css::colour::{self, hex};
use crate::css::tokens::{Token, print, split, words};
use crate::css::value::{Context, evaluate};
use serde_json::{Value as Json, json};

const BLENDS: &str = "normal multiply screen overlay darken lighten color-dodge color-burn hard-light soft-light difference exclusion hue saturation color luminosity";

const BOXES: &str = "border-box padding-box content-box";
const CLIPS: &str = "border-box padding-box content-box text border-area";
const MASKED: &str = "border-box padding-box content-box fill-box stroke-box view-box no-clip";
const MODES: &str = "add subtract intersect exclude";

pub fn declare(name: &'static str, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let (family, part) = name.split_once('-').unwrap_or((name, ""));
    let mask = family == "mask";
    let json = match part {
        "" => return whole(mask, value, context, out),
        "image" => {
            let mut found = layers(value, |layer| pictured(layer, mask, context))?;
            if found.iter().all(Json::is_null) {
                found.clear();
            }
            json!(found)
        }
        "size" => json!(layers(value, |layer| size(layer, context))?),
        "position" => json!(layers(value, |layer| placed(layer, context))?),
        "position-x" | "position-y" => {
            let both = if mask {
                "mask-position"
            } else {
                "background-position"
            };
            let at = usize::from(part.ends_with('y'));
            let side = if at == 0 { "top" } else { "left" };
            let read = |layer: &[Token]| {
                let mut both = layer.to_vec();
                match at {
                    0 => both.push(Token::Ident(side.into())),
                    _ => both.insert(0, Token::Ident(side.into())),
                }
                Ok(placed(&both, context)?[at].clone())
            };
            out.push((both, json!({"axis": at, "all": layers(value, read)?})));
            return Ok(());
        }
        "repeat" => json!(layers(value, repeat)?),
        "attachment" => json!(layers(value, |layer| choice(layer, "scroll local fixed"))?),
        "origin" if mask => json!(layers(value, |layer| choice(layer, MASKED))?),
        "clip" if mask => json!(layers(value, |layer| choice(layer, MASKED))?),
        "origin" => json!(layers(value, |layer| choice(layer, BOXES))?),
        "clip" => json!(layers(value, |layer| choice(layer, CLIPS))?),
        "composite" => json!(layers(value, composite)?),
        "mode" => json!(layers(value, |layer| choice(
            layer,
            "match-source alpha luminance"
        ))?),
        _ => json!(layers(value, |layer| choice(layer, BLENDS))?),
    };
    out.push((name, json));
    Ok(())
}

fn composite(value: &[Token]) -> Outcome<Json> {
    let given = print(value);
    let known = match given.as_str() {
        "source-over" => "add",
        "source-in" => "intersect",
        "source-out" => "subtract",
        "xor" => "exclude",
        known => known,
    };
    choice(&[Token::Ident(known.into())], MODES)
}

#[derive(Default)]
struct Layer {
    image: Option<Json>,
    size: Vec<Token>,
    place: Vec<Token>,
    repeat: Vec<Token>,
    boxes: Vec<String>,
    attachment: Option<String>,
    composite: Option<Json>,
    mode: Option<String>,
    colour: Option<String>,
}

pub fn is_image(name: &str) -> bool {
    name.ends_with("gradient") || matches!(name, "image-set" | "-webkit-image-set" | "image")
}

fn layer(part: &[Token], mask: bool, context: &Context) -> Outcome<Layer> {
    let mut layer = Layer::default();
    let (mut before, mut sized) = ("", false);
    for word in words(part) {
        let alone = std::slice::from_ref(word);
        let kind = match word {
            Token::Delim('/') => "slash",
            Token::Ident(name) if matches!(name.as_str(), "cover" | "contain" | "auto") => "size",
            Token::Ident(name) if name.contains("repeat") || name == "round" || name == "space" => {
                "repeat"
            }
            Token::Ident(name)
                if matches!(
                    name.as_str(),
                    "left" | "right" | "top" | "bottom" | "center"
                ) =>
            {
                "place"
            }
            _ if evaluate(alone, context).is_err() => "",
            _ if matches!(before, "slash" | "size") => "size",
            _ => "place",
        };
        let fits = match kind {
            "slash" => before == "place" && !std::mem::replace(&mut sized, true),
            "size" => matches!(before, "slash" | "size"),
            "place" => layer.place.is_empty() || before == kind,
            "repeat" => layer.repeat.is_empty() || before == kind,
            _ => before != "slash",
        };
        if !fits {
            return Err(misplaced(alone));
        }
        before = kind;
        match word {
            _ if kind == "slash" => {}
            _ if kind == "size" => layer.size.push(word.clone()),
            _ if kind == "place" => layer.place.push(word.clone()),
            _ if kind == "repeat" => layer.repeat.push(word.clone()),
            Token::Url(_) => once(&mut layer.image, pictured(alone, mask, context)?, alone)?,
            Token::Function(name, _) if is_image(name) || name == "-liquid-icon" => {
                once(&mut layer.image, image(alone, context)?, alone)?;
            }
            Token::Ident(name)
                if name.ends_with("-box")
                    || (name == "no-clip" && mask)
                    || (name == "text" && !mask) =>
            {
                if layer.boxes.len() == 2 {
                    return Err(misplaced(alone));
                }
                layer.boxes.push(name.clone());
            }
            Token::Ident(name) if name == "none" => once(&mut layer.image, Json::Null, alone)?,
            Token::Ident(name) if matches!(name.as_str(), "scroll" | "local" | "fixed") => {
                once(&mut layer.attachment, name.clone(), alone)?;
            }
            Token::Ident(name)
                if mask && matches!(name.as_str(), "alpha" | "luminance" | "match-source") =>
            {
                once(&mut layer.mode, name.clone(), alone)?;
            }
            Token::Ident(_) if mask && composite(alone).is_ok() => {
                once(&mut layer.composite, composite(alone)?, alone)?;
            }
            _ if mask => return Err(format!("{word} does not belong in a mask")),
            _ => once(&mut layer.colour, hex(colour::parse(word, context)?), alone)?,
        }
    }
    if before == "slash" {
        return Err(MISSING.into());
    }
    Ok(layer)
}

fn whole(mask: bool, value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let layers = layers(value, |part| layer(part, mask, context))?;
    let (last, others) = layers.split_last().ok_or("it has no layer")?;
    if let Some(colour) = others.iter().find_map(|layer| layer.colour.as_ref()) {
        return Err(format!("{colour}: only the last layer can be a colour"));
    }
    let mut columns: [Vec<Json>; 9] = Default::default();
    for layer in &layers {
        let given =
            |value: &[Token], usual: Json, read: &dyn Fn(&[Token]) -> Outcome<Json>| match value {
                [] => Ok(usual),
                value => read(value),
            };
        let clip = layer.boxes.iter().rfind(|name| *name != "no-clip");
        let clip = clip.filter(|_| !layer.boxes.iter().any(|name| name == "no-clip"));
        let origin = layer.boxes.iter().find(|name| name.ends_with("-box"));
        let usual = if mask { "border-box" } else { "padding-box" };
        let open = if layer.boxes.is_empty() {
            "border-box"
        } else {
            "no-clip"
        };
        let row = [
            layer.image.clone().unwrap_or(Json::Null),
            given(&layer.size, json!("auto"), &|value| size(value, context))?,
            given(&layer.place, json!([0, 0]), &|value| placed(value, context))?,
            given(&layer.repeat, json!(["repeat", "repeat"]), &repeat)?,
            json!(clip.map_or(open, String::as_str)),
            json!(origin.map_or(usual, String::as_str)),
            json!(layer.attachment.as_deref().unwrap_or("scroll")),
            layer.composite.clone().unwrap_or(json!("add")),
            json!(layer.mode.as_deref().unwrap_or("match-source")),
        ];
        for (column, value) in columns.iter_mut().zip(row) {
            column.push(value);
        }
    }
    if columns[0].iter().all(Json::is_null) {
        columns[0].clear();
    }
    let colour = last.colour.as_deref().unwrap_or("#00000000");
    let names = match mask {
        true => [
            "mask-image",
            "mask-size",
            "mask-position",
            "mask-repeat",
            "mask-clip",
            "mask-origin",
            "",
            "mask-composite",
            "mask-mode",
        ],
        false => {
            out.push(("background-color", json!(colour)));
            [
                "background-image",
                "background-size",
                "background-position",
                "background-repeat",
                "background-clip",
                "background-origin",
                "background-attachment",
                "",
                "",
            ]
        }
    };
    let pairs = names.into_iter().zip(columns.map(|column| json!(column)));
    out.extend(pairs.filter(|(name, _)| !name.is_empty()));
    Ok(())
}

fn repeat(value: &[Token]) -> Outcome<Json> {
    const WAYS: [&str; 4] = ["repeat", "no-repeat", "round", "space"];
    at_most(value, 2)?;
    let parts: Vec<String> = words(value).into_iter().map(Token::to_string).collect();
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    let pair = match parts.as_slice() {
        ["repeat-x"] => ["repeat", "no-repeat"],
        ["repeat-y"] => ["no-repeat", "repeat"],
        [one] if WAYS.contains(one) => [*one, *one],
        [x, y] if WAYS.contains(x) && WAYS.contains(y) => [*x, *y],
        _ => return Err("use repeat, no-repeat, repeat-x, repeat-y, round or space".into()),
    };
    Ok(json!(pair))
}

fn size(value: &[Token], context: &Context) -> Outcome<Json> {
    if is(value, "cover") || is(value, "contain") || is(value, "auto") {
        return Ok(json!(print(value)));
    }
    at_most(value, 2)?;
    let parts = words(value);
    let is_foreign = |word: &&&Token| matches!(word, Token::Ident(word) if word != "auto");
    if let Some(word) = parts.iter().find(is_foreign) {
        return Err(misplaced(std::slice::from_ref(*word)));
    }
    let side = |token: Option<&&Token>| match token {
        None => Ok(json!("auto")),
        Some(Token::Ident(auto)) if auto == "auto" => Ok(json!("auto")),
        Some(token) => {
            Ok::<_, String>(expression(std::slice::from_ref(*token), true, context)?.json())
        }
    };
    Ok(json!([side(parts.first())?, side(parts.get(1))?]))
}

fn pictured(value: &[Token], mask: bool, context: &Context) -> Outcome<Json> {
    match value {
        [Token::Url(url)] if mask && url.starts_with('#') => reference(url, "a <mask>"),
        value => image(value, context),
    }
}

pub fn image(value: &[Token], context: &Context) -> Outcome<Json> {
    match value {
        [Token::Ident(none)] if none == "none" => Ok(Json::Null),
        [Token::Url(url)] => Ok(json!({"url": assets::locate(url, &context.folder)?})),
        [Token::Function(name, args)] if name.ends_with("gradient") => {
            gradient(name, args, context)
        }
        [Token::Function(name, args)] if name.ends_with("image-set") => set(args, context),
        [Token::Function(name, args)] if name == "-liquid-icon" => icon(args, context),
        _ => Err(
            "use url(\"./file.png\"), linear-gradient(), radial-gradient() or conic-gradient()"
                .into(),
        ),
    }
}

fn set(args: &[Token], context: &Context) -> Outcome<Json> {
    let mut best: Option<(f64, Json)> = None;
    for part in split(args, &Token::Comma) {
        let parts = words(part);
        let mut scale = None;
        for word in parts.iter().skip(1) {
            let alone = std::slice::from_ref(*word);
            match word {
                Token::Dimension(number, unit) if unit == "x" || unit == "dppx" => {
                    once(&mut scale, *number, alone)?;
                }
                Token::Dimension(number, unit) if unit == "dpi" => {
                    once(&mut scale, number / 96.0, alone)?;
                }
                Token::Function(kind, _) if kind == "type" => {}
                _ => return Err("image-set() takes images with 1x or 2x".into()),
            }
        }
        let scale = scale.unwrap_or(1.0);
        let first = match parts.first() {
            Some(Token::Text(url)) => Token::Url(url.clone()),
            Some(first) => (*first).clone(),
            None => return Err("image-set() has an empty entry".into()),
        };
        let mut found = image(&[first], context)?;
        found["scale"] = json!(scale);
        let closer = |held: &(f64, Json)| match held.0 >= context.scale {
            true => scale >= context.scale && scale < held.0,
            false => scale > held.0,
        };
        if best.as_ref().is_none_or(closer) {
            best = Some((scale, found));
        }
    }
    best.map(|(_, image)| image)
        .ok_or_else(|| "image-set() is empty".into())
}

fn icon(args: &[Token], context: &Context) -> Outcome<Json> {
    match words(args).as_slice() {
        [Token::Ident(name), colour] => {
            Ok(json!({"icon": name, "ink": hex(colour::parse(colour, context)?)}))
        }
        _ => Err("an icon has a name and a colour".into()),
    }
}
