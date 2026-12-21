use super::gradient::gradient;
use super::position::position;
use super::{Outcome, Props, choice, expression, is, layers};
use crate::css::assets;
use crate::css::colour::{self, hex};
use crate::css::tokens::{Token, print, words};
use crate::css::value::{Context, evaluate};
use serde_json::{Value as Json, json};

const BLENDS: &str = "normal multiply screen overlay darken lighten color-dodge color-burn hard-light soft-light difference exclusion hue saturation color luminosity";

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
        _ => json!(layers(value, |layer| choice(layer, BLENDS))?),
    };
    out.push((name, json));
    Ok(())
}

#[derive(Default)]
struct Layer {
    image: Json,
    size: Vec<Token>,
    place: Vec<Token>,
    repeat: Vec<Token>,
    clip: Option<String>,
    colour: Option<String>,
}

fn layer(part: &[Token], context: &Context) -> Outcome<Layer> {
    let mut layer = Layer::default();
    let mut after_slash = false;
    for word in words(part) {
        let alone = std::slice::from_ref(word);
        match word {
            Token::Delim('/') => after_slash = true,
            Token::Url(_) => layer.image = image(alone, context)?,
            Token::Function(name, _) if name.ends_with("gradient") || name == "-liquid-icon" => {
                layer.image = image(alone, context)?
            }
            Token::Ident(name) if name.contains("repeat") || name == "round" => {
                layer.repeat.push(word.clone())
            }
            Token::Ident(name) if name.ends_with("-box") || name == "text" => {
                layer.clip = Some(name.clone())
            }
            Token::Ident(name) if matches!(name.as_str(), "none" | "scroll" | "local") => {}
            Token::Ident(name) if name == "fixed" => {
                return Err("fixed backgrounds do not work in Apps; leave fixed out".into());
            }
            Token::Ident(name) if matches!(name.as_str(), "cover" | "contain" | "auto") => {
                layer.size.push(word.clone())
            }
            Token::Ident(name)
                if matches!(
                    name.as_str(),
                    "left" | "right" | "top" | "bottom" | "center"
                ) =>
            {
                layer.place.push(word.clone())
            }
            _ if evaluate(alone, context).is_ok() => match after_slash {
                true => layer.size.push(word.clone()),
                false => layer.place.push(word.clone()),
            },
            _ => layer.colour = Some(hex(colour::parse(word, context)?)),
        }
    }
    Ok(layer)
}

fn background(value: &[Token], context: &Context, out: &mut Props) -> Outcome {
    let layers = layers(value, |part| layer(part, context))?;
    let (last, others) = layers.split_last().ok_or("it has no layer")?;
    if let Some(colour) = others.iter().find_map(|layer| layer.colour.as_ref()) {
        return Err(format!("{colour}: only the last layer can be a colour"));
    }
    let mut columns: [Vec<Json>; 5] = Default::default();
    for layer in &layers {
        let given =
            |value: &[Token], usual: Json, read: &dyn Fn(&[Token]) -> Outcome<Json>| match value {
                [] => Ok(usual),
                value => read(value),
            };
        let row = [
            layer.image.clone(),
            given(&layer.size, json!("auto"), &|value| size(value, context))?,
            given(&layer.place, json!([0, 0]), &|value| {
                position(value, context)
            })?,
            given(&layer.repeat, json!(["repeat", "repeat"]), &repeat)?,
            json!(layer.clip.as_deref().unwrap_or("border-box")),
        ];
        for (column, value) in columns.iter_mut().zip(row) {
            column.push(value);
        }
    }
    let colour = last.colour.as_deref().unwrap_or("#00000000");
    out.push(("background-color", json!(colour)));
    if columns[0].iter().all(Json::is_null) {
        columns[0].clear();
    }
    let names = [
        "background-image",
        "background-size",
        "background-position",
        "background-repeat",
        "background-clip",
    ];
    out.extend(names.into_iter().zip(columns.map(|column| json!(column))));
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

fn image(value: &[Token], context: &Context) -> Outcome<Json> {
    match value {
        [Token::Ident(none)] if none == "none" => Ok(Json::Null),
        [Token::Url(url)] => Ok(json!({"url": assets::locate(url, &context.folder)?})),
        [Token::Function(name, args)] if name.ends_with("gradient") => {
            gradient(name, args, context)
        }
        [Token::Function(name, args)] if name == "-liquid-icon" => icon(args, context),
        _ => Err(
            "use url(\"./file.png\"), linear-gradient(), radial-gradient() or conic-gradient()"
                .into(),
        ),
    }
}

fn icon(args: &[Token], context: &Context) -> Outcome<Json> {
    match words(args).as_slice() {
        [Token::Ident(name), colour] => {
            Ok(json!({"icon": name, "ink": hex(colour::parse(colour, context)?)}))
        }
        _ => Err("an icon has a name and a colour".into()),
    }
}
