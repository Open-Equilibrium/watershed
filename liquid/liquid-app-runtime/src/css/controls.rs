use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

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
        values.retain(|name, _| !is_decor(name) && !name.starts_with("padding-"));
    } else if decorated || shadowed(tag, values) {
        values.insert("appearance", json!("styled"));
        return;
    }
    if dark {
        values.insert("appearance", json!("dark"));
    }
}
