use crate::{AppError, AppErrorKind, MAX_VIEW_BYTES, MAX_VIEW_NODES};
use serde_json::Value;

const COLOURS: [&str; 9] = [
    "text",
    "textMuted",
    "accent",
    "success",
    "warning",
    "danger",
    "data1",
    "data2",
    "data3",
];
const SHAPES: [&str; 5] = ["Rect", "Circle", "Line", "Path", "Label"];

type Drawing = (f64, f64);

pub fn check(tree: &Value) -> Result<(), AppError> {
    if count_nodes(tree) > MAX_VIEW_NODES {
        return Err(fail(
            AppErrorKind::Limit,
            format!("the App view has more than {MAX_VIEW_NODES} nodes"),
        ));
    }
    if tree.to_string().len() > MAX_VIEW_BYTES {
        return Err(fail(
            AppErrorKind::Limit,
            format!("the App view is over {MAX_VIEW_BYTES} bytes"),
        ));
    }
    element(tree, None)
}

fn count_nodes(tree: &Value) -> usize {
    1 + tree["children"].as_array().map_or(0, |children| {
        children
            .iter()
            .filter(|child| child.is_object())
            .map(count_nodes)
            .sum()
    })
}

fn element(node: &Value, drawing: Option<Drawing>) -> Result<(), AppError> {
    let Some(kind) = node["type"].as_str() else {
        return match drawing {
            Some(_) => Err(run("a Drawing holds only shapes")),
            None => Ok(()),
        };
    };
    let props = &node["props"];
    colour(kind, props)?;
    if drawing.is_some() && !SHAPES.contains(&kind) {
        return Err(run(format!(
            "{kind} cannot be inside a Drawing; a Drawing holds only shapes"
        )));
    }
    if kind == "Drawing" {
        let size = (
            number(kind, props, "width")?,
            number(kind, props, "height")?,
        );
        if size.0 <= 0.0 || size.1 <= 0.0 {
            return Err(run(format!("{kind}: width and height must be above 0")));
        }
        return children(node, Some(size));
    }
    if SHAPES.contains(&kind) {
        return match drawing {
            Some(size) => shape(kind, props, size),
            None => Err(run(format!("{kind} must be inside a Drawing"))),
        };
    }
    children(node, None)
}

fn children(node: &Value, drawing: Option<Drawing>) -> Result<(), AppError> {
    node["children"].as_array().map_or(Ok(()), |children| {
        children
            .iter()
            .try_for_each(|child| element(child, drawing))
    })
}

fn shape(kind: &str, props: &Value, (width, height): Drawing) -> Result<(), AppError> {
    match kind {
        "Rect" => {
            let (x, y) = (number(kind, props, "x")?, number(kind, props, "y")?);
            let (w, h) = (
                number(kind, props, "width")?,
                number(kind, props, "height")?,
            );
            across(kind, "x", x, width)?;
            across(kind, "x + width", x + w, width)?;
            across(kind, "width", w, width)?;
            across(kind, "y", y, height)?;
            across(kind, "y + height", y + h, height)?;
            across(kind, "height", h, height)
        }
        "Circle" => {
            let (cx, cy, r) = (
                number(kind, props, "cx")?,
                number(kind, props, "cy")?,
                number(kind, props, "r")?,
            );
            across(kind, "r", r, width)?;
            across(kind, "cx - r", cx - r, width)?;
            across(kind, "cx + r", cx + r, width)?;
            across(kind, "cy - r", cy - r, height)?;
            across(kind, "cy + r", cy + r, height)
        }
        "Line" => {
            across(kind, "x1", number(kind, props, "x1")?, width)?;
            across(kind, "x2", number(kind, props, "x2")?, width)?;
            across(kind, "y1", number(kind, props, "y1")?, height)?;
            across(kind, "y2", number(kind, props, "y2")?, height)
        }
        "Label" => {
            across(kind, "x", number(kind, props, "x")?, width)?;
            across(kind, "y", number(kind, props, "y")?, height)?;
            match props.get("text").and_then(Value::as_str) {
                Some(_) => Ok(()),
                None => Err(run(format!("{kind}: text must be text"))),
            }
        }
        _ => path(kind, props, (width, height)),
    }
}

fn path(kind: &str, props: &Value, (width, height): Drawing) -> Result<(), AppError> {
    let fails = || {
        run(format!(
            "{kind}: d takes M x y, L x y and Z, starting with M"
        ))
    };
    let d = props.get("d").and_then(Value::as_str).ok_or_else(fails)?;
    let mut tokens = d
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|token| !token.is_empty());
    if tokens.next() != Some("M") {
        return Err(fails());
    }
    let coordinate = |token: Option<&str>| {
        token
            .and_then(|text| text.parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .ok_or_else(fails)
    };
    let mut command = Some("M");
    while let Some(current) = command {
        match current {
            "M" | "L" => {
                let x = coordinate(tokens.next())?;
                let y = coordinate(tokens.next())?;
                across(kind, "d", x, width)?;
                across(kind, "d", y, height)?;
            }
            "Z" => {}
            _ => return Err(fails()),
        }
        command = tokens.next();
    }
    Ok(())
}

fn colour(kind: &str, props: &Value) -> Result<(), AppError> {
    let (allowed, drawn): (&[&str], bool) = match kind {
        "Rect" | "Circle" | "Path" => (&["fill", "stroke"], true),
        "Line" => (&["stroke"], true),
        "Label" => (&["color"], true),
        _ => (&["color"], false),
    };
    for name in ["color", "fill", "stroke"] {
        let Some(value) = props.get(name) else {
            continue;
        };
        if !allowed.contains(&name) {
            if drawn {
                return Err(run(format!(
                    "{kind}: {name} is not a {kind} prop; use {}",
                    allowed.join(" and ")
                )));
            }
            continue;
        }
        match value {
            Value::String(token) if COLOURS.contains(&token.as_str()) => {}
            _ => {
                return Err(run(format!(
                    "{kind}: {name} must be a token name: {}",
                    COLOURS.join(", ")
                )));
            }
        }
    }
    Ok(())
}

fn number(kind: &str, props: &Value, name: &str) -> Result<f64, AppError> {
    props
        .get(name)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
        .ok_or_else(|| run(format!("{kind}: {name} must be a finite number")))
}

fn across(kind: &str, name: &str, value: f64, limit: f64) -> Result<(), AppError> {
    if (0.0..=limit).contains(&value) {
        Ok(())
    } else {
        Err(run(format!("{kind}: {name} must lie inside the Drawing")))
    }
}

fn run(message: impl Into<String>) -> AppError {
    fail(AppErrorKind::Run, message)
}

fn fail(kind: AppErrorKind, message: impl Into<String>) -> AppError {
    AppError::new(kind, message)
}

#[cfg(test)]
mod tests {
    use super::check;
    use serde_json::{Value, json};

    fn drawing(children: Value) -> Value {
        json!({"type": "Drawing", "props": {"width": 100, "height": 100}, "children": children})
    }

    #[test]
    fn a_drawing_inside_a_drawing_is_refused() {
        assert!(check(&drawing(json!([drawing(json!([]))]))).is_err());
    }

    #[test]
    fn a_drawing_under_a_layout_element_is_accepted() {
        let tree = json!({"type": "Stack", "props": {}, "children": [drawing(json!([]))]});
        assert!(check(&tree).is_ok());
    }
}
