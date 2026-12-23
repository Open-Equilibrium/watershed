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

#[derive(Default)]
struct Names<'t> {
    labelled: BTreeSet<&'t str>,
    worded: BTreeSet<&'t str>,
}

impl<'t> Names<'t> {
    fn read(&mut self, node: &'t Value) {
        let props = &node["props"];
        if let Some(id) = props["id"].as_str()
            && (titled(node) || children(node).any(|child| self.speaks(child)))
        {
            self.worded.insert(id);
        }
        children(node).for_each(|child| self.read(child));
    }

    fn label(&mut self, node: &'t Value) {
        if node["type"] == "label"
            && let Some(id) = node["props"]["htmlFor"].as_str()
            && self.speaks(node)
        {
            self.labelled.insert(id);
        }
        children(node).for_each(|child| self.label(child));
    }

    fn called(&self, node: &Value) -> bool {
        let named = node["props"]["aria-labelledby"].as_str().unwrap_or("");
        let mut named = named.split_whitespace();
        titled(node) || named.any(|id| self.worded.contains(id))
    }

    fn speaks(&self, node: &Value) -> bool {
        if worded(node) {
            return true;
        }
        if !node.is_object() || unseen(node) {
            return false;
        }
        self.called(node) || children(node).any(|child| self.speaks(child))
    }
}

fn titled(node: &Value) -> bool {
    let props = &node["props"];
    let names = ["aria-label", "title", "alt"];
    names.iter().any(|name| worded(&props[*name]))
}

fn look<'t>(node: &'t Value, inside: bool, names: &Names<'t>, missing: &mut Missing<'t>) {
    let tag = node["type"].as_str().unwrap_or_default();
    if tag.is_empty() || is_part(tag) || unseen(node) {
        return;
    }
    let props = &node["props"];
    let kind = props["type"].as_str().unwrap_or_default();
    let label = || {
        let own = props["id"].as_str();
        let own = own.is_some_and(|id| names.labelled.contains(id));
        inside || own || names.called(node) || worded(&props["placeholder"])
    };
    match (tag, kind) {
        ("input", "hidden" | "submit" | "reset") => {}
        ("input", "button") if !worded(&props["value"]) && !label() => missing.pressed.push(node),
        ("input" | "select" | "textarea", _) if kind != "button" && !label() => {
            missing.fields.push(node);
        }
        ("button" | "summary", _) if !names.speaks(node) => missing.pressed.push(node),
        ("a", _) if props["href"].is_string() && !names.speaks(node) => missing.pressed.push(node),
        ("img", _) if !props["alt"].is_string() && !names.called(node) => {
            missing.pictures.push(node)
        }
        ("canvas", _) if !names.speaks(node) => missing.drawings.push(node),
        ("svg", _) if props["role"] == "img" && !names.speaks(node) => missing.drawings.push(node),
        _ => {}
    }
    if tag == "img" {
        return;
    }
    let inside = inside || tag == "label" && names.speaks(node);
    children(node).for_each(|child| look(child, inside, names, missing));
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
    let (mut names, mut missing) = (Names::default(), Missing::default());
    names.read(tree);
    names.label(tree);
    look(tree, false, &names, &mut missing);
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
