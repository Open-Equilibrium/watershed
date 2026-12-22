use crate::css::parts::is_part;
use serde_json::Value;
use std::collections::BTreeSet;

const FIELDS: &str = "put it in a <label> or give it an aria-label";
const PRESSED: &str = "write text in it or give it an aria-label";
const PICTURES: &str = "say in alt what it shows, or write alt=\"\" for a decoration";
const DRAWINGS: &str = "say in aria-label what it shows, or write aria-hidden for a decoration";

#[derive(Default)]
struct Missing<'t> {
    fields: Vec<&'t Value>,
    pressed: Vec<&'t Value>,
    pictures: Vec<&'t Value>,
    drawings: Vec<&'t Value>,
}

pub fn children(node: &Value) -> impl Iterator<Item = &Value> {
    node["children"].as_array().into_iter().flatten()
}

fn worded(value: &Value) -> bool {
    match value {
        Value::String(text) => !text.trim().is_empty(),
        Value::Number(_) => true,
        _ => false,
    }
}

pub fn unseen(node: &Value) -> bool {
    let props = &node["props"];
    props["hidden"] == true || props["aria-hidden"] == true || props["aria-hidden"] == "true"
}

fn called(node: &Value) -> bool {
    let props = &node["props"];
    ["aria-label", "aria-labelledby", "title"]
        .iter()
        .any(|name| worded(&props[*name]))
}

fn speaks(node: &Value) -> bool {
    if worded(node) {
        return true;
    }
    if !node.is_object() || unseen(node) {
        return false;
    }
    called(node) || worded(&node["props"]["alt"]) || children(node).any(speaks)
}

fn labelled<'t>(node: &'t Value, ids: &mut BTreeSet<&'t str>) {
    if node["type"] == "label"
        && let Some(id) = node["props"]["htmlFor"].as_str()
        && speaks(node)
    {
        ids.insert(id);
    }
    children(node).for_each(|child| labelled(child, ids));
}

fn look<'t>(node: &'t Value, inside: bool, ids: &BTreeSet<&str>, missing: &mut Missing<'t>) {
    let tag = node["type"].as_str().unwrap_or_default();
    if tag.is_empty() || is_part(tag) || unseen(node) {
        return;
    }
    let props = &node["props"];
    let kind = props["type"].as_str().unwrap_or_default();
    let label = || {
        let own = props["id"].as_str().is_some_and(|id| ids.contains(id));
        inside || own || called(node) || worded(&props["placeholder"])
    };
    match (tag, kind) {
        ("input", "hidden" | "submit" | "reset") => {}
        ("input", "button") if !worded(&props["value"]) && !label() => missing.pressed.push(node),
        ("input" | "select" | "textarea", _) if kind != "button" && !label() => {
            missing.fields.push(node);
        }
        ("button" | "summary", _) if !speaks(node) => missing.pressed.push(node),
        ("a", _) if props["href"].is_string() && !speaks(node) => missing.pressed.push(node),
        ("img", _) if !props["alt"].is_string() && !called(node) => missing.pictures.push(node),
        ("canvas", _) if !speaks(node) => missing.drawings.push(node),
        ("svg", _) if props["role"] == "img" && !speaks(node) => missing.drawings.push(node),
        _ => {}
    }
    if tag == "img" {
        return;
    }
    let inside = inside || tag == "label" && speaks(node);
    children(node).for_each(|child| look(child, inside, ids, missing));
}

fn written(node: &Value) -> String {
    let mut text = format!("<{}", node["type"].as_str().unwrap_or_default());
    for name in ["type", "id", "className", "href", "src"] {
        if let Some(value) = node["props"][name]
            .as_str()
            .filter(|value| !value.is_empty())
        {
            let value: String = value.chars().take(40).collect();
            text.push_str(&format!(" {name}=\"{value}\""));
        }
    }
    text + ">"
}

fn told(found: &[&Value], what: &str, hint: &str) -> Option<String> {
    let first = written(found.first()?);
    let lacks = match found.len() {
        1 => format!("{first} has no {what}"),
        count => format!("{count} elements have no {what}, for example {first}"),
    };
    Some(format!("{lacks}; {hint}"))
}

pub fn notes(tree: &Value) -> Vec<String> {
    let (mut ids, mut missing) = (BTreeSet::new(), Missing::default());
    labelled(tree, &mut ids);
    look(tree, false, &ids, &mut missing);
    [
        told(&missing.fields, "label", FIELDS),
        told(&missing.pressed, "words", PRESSED),
        told(&missing.pictures, "alt", PICTURES),
        told(&missing.drawings, "name", DRAWINGS),
    ]
    .into_iter()
    .flatten()
    .collect()
}
