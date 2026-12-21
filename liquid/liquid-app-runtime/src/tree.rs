use crate::{
    AppError, MAX_VIEW_BYTES, MAX_VIEW_NODES, MAX_VIEW_TIMERS,
    error::{limit, run},
};
use serde_json::Value;

const COLOURS: &str = "text, textMuted, accent, success, warning, danger, data1, data2, data3";
const SHAPES: [&str; 5] = ["Rect", "Circle", "Line", "Path", "Label"];

pub fn check(tree: &Value) -> Result<(), AppError> {
    if count_nodes(tree) > MAX_VIEW_NODES {
        return Err(limit(format!(
            "the App view has more than {MAX_VIEW_NODES} nodes"
        )));
    }
    if tree["timers"].as_array().map_or(0, Vec::len) > MAX_VIEW_TIMERS {
        return Err(limit(format!(
            "the App view uses useInterval more than {MAX_VIEW_TIMERS} times"
        )));
    }
    if tree.to_string().len() > MAX_VIEW_BYTES {
        return Err(limit(format!(
            "the App view is over {MAX_VIEW_BYTES} bytes"
        )));
    }
    element(tree, None)
}

fn children(node: &Value) -> impl Iterator<Item = &Value> {
    node["children"].as_array().into_iter().flatten()
}

fn count_nodes(node: &Value) -> usize {
    1 + children(node)
        .filter(|child| child.is_object())
        .map(count_nodes)
        .sum::<usize>()
}

fn element(node: &Value, drawing: Option<(f64, f64)>) -> Result<(), AppError> {
    let Some(kind) = node["type"].as_str() else {
        return match drawing {
            Some(_) => Err(run("a Drawing holds only shapes")),
            None => Ok(()),
        };
    };
    let free = |kind: &str| kind.starts_with(|first: char| first.is_ascii_lowercase());
    if drawing.is_none() && free(kind) {
        return children(node).try_for_each(|child| element(child, None));
    }
    if let Some(inner) =
        children(node).find_map(|child| child["type"].as_str().filter(|kind| free(kind)))
    {
        return Err(run(format!(
            "<{kind}> cannot hold <{inner}>; put <{kind}> inside elements, or write the outer one as <div>"
        )));
    }
    let props = &node["props"];
    colour(kind, props)?;
    let inner = match drawing {
        Some(size) if SHAPES.contains(&kind) => return shape(kind, props, size),
        Some(_) => {
            return Err(run(format!(
                "{kind} cannot be inside a Drawing; a Drawing holds only shapes"
            )));
        }
        None if SHAPES.contains(&kind) => {
            return Err(run(format!("{kind} must be inside a Drawing")));
        }
        None if kind == "Drawing" => match numbers(kind, props, ["width", "height"])? {
            [width, height] if width > 0.0 && height > 0.0 => Some((width, height)),
            _ => return Err(run(format!("{kind}: width and height must be above 0"))),
        },
        None => None,
    };
    children(node).try_for_each(|child| element(child, inner))
}

fn shape(kind: &str, props: &Value, (width, height): (f64, f64)) -> Result<(), AppError> {
    let bounds = match kind {
        "Rect" => {
            let [x, y, w, h] = numbers(kind, props, ["x", "y", "width", "height"])?;
            vec![
                ("x", x, width),
                ("x + width", x + w, width),
                ("width", w, width),
                ("y", y, height),
                ("y + height", y + h, height),
                ("height", h, height),
            ]
        }
        "Circle" => {
            let [cx, cy, r] = numbers(kind, props, ["cx", "cy", "r"])?;
            vec![
                ("r", r, width),
                ("cx - r", cx - r, width),
                ("cx + r", cx + r, width),
                ("cy - r", cy - r, height),
                ("cy + r", cy + r, height),
            ]
        }
        "Line" => {
            let [x1, x2, y1, y2] = numbers(kind, props, ["x1", "x2", "y1", "y2"])?;
            vec![
                ("x1", x1, width),
                ("x2", x2, width),
                ("y1", y1, height),
                ("y2", y2, height),
            ]
        }
        "Label" => {
            let [x, y] = numbers(kind, props, ["x", "y"])?;
            if !props["text"].is_string() {
                return Err(run(format!("{kind}: text must be text")));
            }
            vec![("x", x, width), ("y", y, height)]
        }
        _ => path(kind, props)?
            .into_iter()
            .flat_map(|(x, y)| [("d", x, width), ("d", y, height)])
            .collect(),
    };
    match bounds
        .into_iter()
        .find(|(_, value, max)| !(0.0..=*max).contains(value))
    {
        Some((name, ..)) => Err(run(format!("{kind}: {name} must lie inside the Drawing"))),
        None => Ok(()),
    }
}

fn path(kind: &str, props: &Value) -> Result<Vec<(f64, f64)>, AppError> {
    let fails = || {
        run(format!(
            "{kind}: d takes M x y, L x y and Z, starting with M"
        ))
    };
    let d = props["d"].as_str().ok_or_else(fails)?;
    let mut tokens = d
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|token| !token.is_empty());
    let mut points = Vec::new();
    let mut command = tokens.next().filter(|first| *first == "M");
    if command.is_none() {
        return Err(fails());
    }
    while let Some(current) = command {
        match current {
            "M" | "L" => {
                let mut coordinate = || {
                    let value = tokens.next().and_then(|token| token.parse::<f64>().ok());
                    value.filter(|value| value.is_finite()).ok_or_else(fails)
                };
                points.push((coordinate()?, coordinate()?));
            }
            "Z" => {}
            _ => return Err(fails()),
        }
        command = tokens.next();
    }
    Ok(points)
}

fn colour(kind: &str, props: &Value) -> Result<(), AppError> {
    let allowed: &[&str] = match kind {
        "Rect" | "Circle" | "Path" => &["fill", "stroke"],
        "Line" => &["stroke"],
        _ => &["color"],
    };
    for name in ["color", "fill", "stroke"] {
        let Some(value) = props.get(name) else {
            continue;
        };
        if !allowed.contains(&name) {
            if SHAPES.contains(&kind) {
                let message = format!(
                    "{kind}: {name} is not a {kind} prop; use {}",
                    allowed.join(" and ")
                );
                return Err(run(message));
            }
        } else if !value
            .as_str()
            .is_some_and(|token| COLOURS.split(", ").any(|known| known == token))
        {
            return Err(run(format!(
                "{kind}: {name} must be a token name: {COLOURS}"
            )));
        }
    }
    Ok(())
}

fn numbers<const N: usize>(
    kind: &str,
    props: &Value,
    names: [&str; N],
) -> Result<[f64; N], AppError> {
    let mut values = [0.0; N];
    for (value, name) in values.iter_mut().zip(names) {
        let number = props[name].as_f64().filter(|number| number.is_finite());
        *value = number.ok_or_else(|| run(format!("{kind}: {name} must be a finite number")))?;
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    const REFUSALS: &str = r#"
{"type":"Drawing","props":{"width":1,"height":1}} => Drawing cannot be inside a Drawing
{"type":"Rect","props":{"x":5,"y":0,"width":6,"height":1}} => Rect: x + width must lie inside the Drawing
{"type":"Path","props":{"d":"L 1 1"}} => Path: d takes M x y, L x y and Z, starting with M
{"type":"Path","props":{"d":"M 1 inf"}} => Path: d takes M x y, L x y and Z, starting with M
{"type":"Path","props":{"d":"M 1 1 C 2 2"}} => Path: d takes M x y, L x y and Z, starting with M
{"type":"Path","props":{"d":"M 1 11"}} => Path: d must lie inside the Drawing
{"type":"Line","props":{"x1":0,"x2":1,"y1":0,"y2":0,"fill":"accent"}} => Line: fill is not a Line prop; use stroke
{"type":"Rect","props":{"x":0,"y":0,"width":1,"height":1,"fill":"red"}} => Rect: fill must be a token name: text,
{"type":"Label","props":{"x":1,"y":1}} => Label: text must be text
{"type":"Label","props":{"x":1,"y":"1","text":"a"}} => Label: y must be a finite number
{"type":"Text"} => Text cannot be inside a Drawing
"loose text" => a Drawing holds only shapes"#;

    #[test]
    fn shapes_live_only_inside_one_drawing_within_its_bounds_and_the_view_size() {
        let drawing = |shape| json!({"type": "Drawing", "props": {"width": 10, "height": 10}, "children": [shape]});
        let refused = |view: Value, refusal: &str| {
            let error = super::check(&view).expect_err(refusal);
            assert!(error.message().starts_with(refusal), "{refusal}: {error}");
        };
        let rect = json!({"type": "Rect", "props": {"x": 1, "y": 1, "width": 9, "height": 9}});
        for fine in [
            json!({"type": "Stack", "children": [drawing(rect.clone())]}),
            drawing(json!({"type": "Path", "props": {"d": "M 1,1 L 9 9 Z", "fill": "accent"}})),
            drawing(json!({"type": "Line", "props": {"x1": 0, "x2": 10, "y1": 5, "y2": 5}})),
        ] {
            assert!(super::check(&fine).is_ok(), "{fine}");
        }
        for (shape, refusal) in REFUSALS.lines().filter_map(|case| case.split_once(" => ")) {
            refused(drawing(serde_json::from_str(shape).expect("JSON")), refusal);
        }
        let loose = json!({"type": "Stack", "children": [rect]});
        refused(loose, "Rect must be inside a Drawing");
        let flat = json!({"type": "Drawing", "props": {"width": 0, "height": 1}});
        refused(flat, "Drawing: width and height must be above 0");
        let crowded = json!({"type": "Stack", "children": vec![json!({}); crate::MAX_VIEW_NODES]});
        refused(crowded, "the App view has more than");
        let timers = vec![json!([1, 50]); crate::MAX_VIEW_TIMERS + 1];
        let busy = json!({"type": "Stack", "timers": timers});
        refused(busy, "the App view uses useInterval more than");
        let heavy = json!({"type": "Text", "props": {"text": "a".repeat(crate::MAX_VIEW_BYTES)}});
        refused(heavy, "the App view is over");
    }
}
