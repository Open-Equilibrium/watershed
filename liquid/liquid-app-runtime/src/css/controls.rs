use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

const EDGES: [&str; 4] = [
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
];

type Values = BTreeMap<&'static str, Json>;

pub fn is_decor(name: &str) -> bool {
    name.starts_with("background-") || name.starts_with("border-")
}

fn is_native_only(tag: &str, kind: &str) -> bool {
    tag == "::-webkit-slider-thumb"
        || tag == "input" && matches!(kind, "checkbox" | "radio" | "range")
}

fn shadowed(tag: &str, values: &Values) -> bool {
    let shadows = values.get("box-shadow").and_then(Json::as_array);
    matches!(tag, "input" | "textarea" | "select") && shadows.is_some_and(|all| !all.is_empty())
}

pub fn settle(tag: &str, kind: &str, values: &mut Values, decorated: bool, dark: bool) {
    if tag == "input"
        && kind == "file"
        && let Some(display) = values.get_mut("display")
    {
        match display.as_str() {
            Some("flex" | "grid") => *display = json!("block"),
            Some("inline-flex" | "inline-grid") => *display = json!("inline-block"),
            _ => {}
        }
    }
    let Some(look) = values.get_mut("appearance") else {
        return;
    };
    if look != "auto" {
        if dark {
            *look = json!("none dark");
        }
        return;
    }
    if is_native_only(tag, kind) {
        let padded = kind == "range";
        let edged =
            |name: &str| padded && matches!(name.rsplit_once('-'), Some((_, "width" | "style")));
        let kept = |name: &str| match is_decor(name) {
            true => edged(name),
            false => padded || !name.starts_with("padding-"),
        };
        values.retain(|name, _| kept(name));
        if padded {
            for side in EDGES {
                values.insert(side, json!("#00000000"));
            }
        }
    } else if decorated || shadowed(tag, values) {
        values.insert("appearance", json!("styled"));
        return;
    }
    if dark {
        values.insert("appearance", json!("dark"));
    }
}
