use super::cascade::Surroundings;
use super::parts;
use super::script;
use super::selector::{Element, Selectors};
use super::svg::ELEMENTS;
use super::work::Work;
use serde_json::Value as Json;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

const FIELDS: [&str; 7] = [
    "button", "input", "select", "textarea", "optgroup", "option", "fieldset",
];

pub struct Node<'t> {
    pub json: &'t Json,
    pub tag: &'t str,
    pub classes: Vec<&'t str>,
    parent: Option<usize>,
    previous: Option<usize>,
    pub children: Vec<usize>,
    pub parts: Vec<usize>,
    index: usize,
}

pub struct Elements<'t> {
    pub nodes: Vec<Node<'t>>,
    pub around: &'t Surroundings,
    within: BTreeSet<usize>,
    pub work: Work,
    names: BTreeMap<&'t str, usize>,
    pub native: Cell<Option<usize>>,
    pub guise: Cell<Guise>,
}

impl Elements<'_> {
    pub fn trail(&self, index: usize, tell: &mut dyn FnMut(&str, Option<u64>, usize)) {
        let mut at = Some(index);
        while let Some(index) = at {
            let node = &self.nodes[index];
            let key = node.json["props"]["key"].as_u64();
            let (mut place, mut passed) = (0, 1);
            let mut before = node.previous.filter(|_| key.is_none());
            while let Some(index) = before {
                place += usize::from(self.nodes[index].tag == node.tag);
                passed += 1;
                before = self.nodes[index].previous;
            }
            self.work.spend(passed);
            tell(node.tag, key, place);
            at = node.parent.filter(|_| key.is_none());
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Guise {
    Both,
    Html,
    Body,
}

const OUTER: usize = usize::MAX;

#[derive(Clone, Copy)]
pub struct At<'a, 't>(pub &'a Elements<'t>, pub usize);

impl<'t> At<'_, 't> {
    fn node(&self) -> &Node<'t> {
        &self.0.nodes[if self.1 == OUTER { 0 } else { self.1 }]
    }

    pub fn written(&self) -> String {
        self.node().json["props"].to_string()
    }

    fn siblings(&self) -> &[usize] {
        self.node()
            .parent
            .map_or(&[], |parent| &self.0.nodes[parent].children)
    }
}

impl Element for At<'_, '_> {
    fn is(self, tag: &str) -> bool {
        if self.1 == OUTER {
            return tag == "html";
        }
        let held = self.node().tag;
        if self.1 == 0 && self.0.guise.get() != Guise::Both {
            let html = self.0.guise.get() == Guise::Html;
            return tag == if html { "html" } else { "body" };
        }
        held == tag
            || (self.1 == 0 && tag == "body")
            || (held.eq_ignore_ascii_case(tag) && held.is_ascii())
    }

    fn attribute(self, name: &str) -> Option<String> {
        let json = self.node().json;
        let name = match name {
            "class" => "className",
            "for" => "htmlFor",
            "open" if json["now"]["open"] == true => return Some(String::new()),
            "open" if json["now"]["open"] == false => return None,
            name => name,
        };
        let props = json["props"].as_object()?;
        self.spend(props.len() / 8);
        let same = |(held, _): &(&String, &Json)| held.eq_ignore_ascii_case(name);
        match props
            .get_key_value(name)
            .or_else(|| props.iter().find(same))?
        {
            (_, Json::String(text)) => {
                self.spend(text.len() / 32);
                Some(text.clone())
            }
            (_, Json::Number(number)) => Some(number.to_string()),
            (held, Json::Bool(set)) if spelled(held) => Some(set.to_string()),
            (_, Json::Bool(true)) => Some(String::new()),
            _ => None,
        }
    }

    fn flag(self, name: &str) -> bool {
        if name == "-liquid-native" {
            return self.0.native.get() == Some(self.1);
        }
        if matches!(name, "link" | "any-link" | "visited") {
            let links = matches!(self.node().tag, "a" | "area") && self.attribute("href").is_some();
            return links && name != "visited";
        }
        let json = self.node().json;
        let Some(flags) = json["now"]["is"].as_str() else {
            let off = self.attribute("disabled").is_some();
            return match name {
                "disabled" => off,
                "enabled" => !off && FIELDS.contains(&self.node().tag),
                "checked" => self.attribute("checked").is_some(),
                "read-only" => true,
                _ => false,
            };
        };
        match name {
            "read-only" => !flags.split(' ').any(|flag| flag == "read-write"),
            name => flags.split(' ').any(|flag| flag == name),
        }
    }

    fn has_class(self, name: &str) -> bool {
        let classes = &self.node().classes;
        self.spend(classes.len() / 8);
        classes.contains(&name)
    }

    fn states(self) -> u8 {
        let (id, around) = (self.1 as u32, self.0.around);
        let editing = |focus: u32| {
            let field = self.0.nodes.get(focus as usize);
            field.is_some_and(|field| {
                field.parent == Some(self.1) && field.classes.contains(&"-liquid-editable")
            })
        };
        let focused = around
            .focus
            .is_some_and(|focus| focus == id || editing(focus));
        let bits = [
            around.hover.contains(&id),
            around.active.contains(&id),
            focused,
            focused && around.keyboard,
            self.0.within.contains(&self.1),
        ];
        bits.iter()
            .enumerate()
            .fold(0, |all, (bit, set)| all | (u8::from(*set) << bit))
    }

    fn is_part(self) -> bool {
        parts::is_part(self.node().tag)
    }

    fn leans(self) -> bool {
        let mut read = 0;
        let leans = script::leans(self.node().json, &mut read);
        self.spend(read / 8);
        leans.unwrap_or(false)
    }

    fn parent(self) -> Option<Self> {
        if self.1 == 0 && self.0.guise.get() == Guise::Body {
            return Some(At(self.0, OUTER));
        }
        self.node().parent.map(|parent| At(self.0, parent))
    }

    fn previous(self) -> Option<Self> {
        self.node().previous.map(|previous| At(self.0, previous))
    }

    fn place(self, end: bool, typed: bool) -> i64 {
        let siblings = self.siblings();
        self.spend(siblings.len() / 8);
        if siblings.is_empty() {
            return 1;
        }
        let same = |other: &&usize| !typed || self.0.nodes[**other].tag == self.node().tag;
        let index = self.node().index;
        let count = match end {
            false if !typed => index + 1,
            true if !typed => siblings.len() - index,
            false => siblings[..=index].iter().filter(same).count(),
            true => siblings[index..].iter().filter(same).count(),
        };
        count as i64
    }

    fn is_same(self, other: Self) -> bool {
        self.1 == other.1
    }

    fn next(self) -> Option<Self> {
        let next = self.siblings().get(self.node().index + 1);
        next.map(|next| At(self.0, *next))
    }

    fn child(self) -> Option<Self> {
        self.node().children.first().map(|child| At(self.0, *child))
    }

    fn spend(self, steps: usize) -> bool {
        self.0.work.spend(steps)
    }

    fn blame(self, place: impl FnOnce() -> String) {
        self.0.work.blame(place);
    }

    fn once(self, group: &Selectors, lenient: bool, find: impl FnOnce() -> bool) -> bool {
        let way = self.0.guise.get() as u8 * 2 + u8::from(lenient);
        let asked = (Rc::as_ptr(group) as usize, self.1, way);
        self.0.work.once(asked, find)
    }

    fn is_empty(self) -> bool {
        let children = self.node().json["children"].as_array();
        self.spend(children.map_or(0, Vec::len) / 8);
        let real = |child: &Json| match child.as_str() {
            Some(text) => !text.is_empty(),
            None => child["type"]
                .as_str()
                .is_none_or(|tag| !parts::is_part(tag)),
        };
        !children.is_some_and(|children| children.iter().any(real))
    }
}

impl<'t> Elements<'t> {
    pub fn named(&self, link: &str) -> Option<usize> {
        self.names.get(link.strip_prefix('#')?).copied()
    }

    pub fn within_drawing(&self, index: usize) -> bool {
        let parent = self.nodes[index].parent;
        parent.is_some_and(|parent| ELEMENTS.contains(&self.nodes[parent].tag))
    }

    pub fn holds(&self, outer: usize, inner: usize) -> bool {
        let mut at = Some(inner);
        while let Some(index) = at.filter(|index| *index != outer) {
            at = self.nodes[index].parent;
        }
        at.is_some()
    }

    pub fn new(root: &'t Json, around: &'t Surroundings) -> Self {
        let mut elements = Self {
            nodes: Vec::new(),
            around,
            within: BTreeSet::new(),
            work: Work::default(),
            names: BTreeMap::new(),
            native: Cell::new(None),
            guise: Cell::new(Guise::Both),
        };
        let mut waiting = Vec::new();
        elements.add(root, None, None, 0, &mut waiting);
        while let Some((json, parent)) = waiting.pop() {
            let id = elements.add(json, Some(parent), None, 0, &mut waiting);
            elements.nodes[parent].parts.push(id);
        }
        let mut at = around
            .focus
            .map(|focus| focus as usize)
            .filter(|focus| *focus < elements.nodes.len());
        while let Some(index) = at {
            elements.within.insert(index);
            at = elements.nodes[index].parent;
        }
        elements
    }

    fn add(
        &mut self,
        json: &'t Json,
        parent: Option<usize>,
        previous: Option<usize>,
        index: usize,
        waiting: &mut Vec<(&'t Json, usize)>,
    ) -> usize {
        let id = self.nodes.len();
        if let Some(name) = json["props"]["id"].as_str() {
            self.names.entry(name).or_insert(id);
        }
        self.nodes.push(Node {
            json,
            tag: json["type"].as_str().unwrap_or(""),
            classes: json["props"]["className"]
                .as_str()
                .unwrap_or("")
                .split_whitespace()
                .collect(),
            parent,
            previous,
            children: Vec::new(),
            parts: Vec::new(),
            index,
        });
        let mut last = None;
        let mut parts = Vec::new();
        for child in json["children"].as_array().into_iter().flatten() {
            if let Some(tag) = child["type"].as_str() {
                if parts::is_part(tag) {
                    parts.push((child, id));
                    continue;
                }
                let place = self.nodes[id].children.len();
                let child = self.add(child, Some(id), last, place, waiting);
                self.nodes[id].children.push(child);
                last = Some(child);
            }
        }
        waiting.extend(parts.into_iter().rev());
        id
    }
}

fn spelled(prop: &str) -> bool {
    prop.starts_with("aria-")
        || prop.starts_with("data-")
        || matches!(prop, "draggable" | "contentEditable" | "spellCheck")
}

#[cfg(test)]
mod tests {
    use super::Elements;
    use crate::MAX_CSS_STEPS;
    use crate::css::Surroundings;
    use serde_json::json;

    #[test]
    fn the_way_to_an_element_costs_every_sibling_it_passes() {
        let many = (0..1000).map(|_| json!({"type": "b", "props": {}, "children": []}));
        let last = json!({"type": "i", "props": {}, "children": []});
        let all: Vec<_> = many.chain([last]).collect();
        let page = json!({"type": "p", "props": {}, "children": all});
        let around = Surroundings::default();
        let elements = Elements::new(&page, &around);
        let most = MAX_CSS_STEPS / 1000;
        let ways = (0..=most).take_while(|_| {
            elements.trail(1001, &mut |_, _, _| {});
            elements.work.check().is_ok()
        });
        assert!(ways.count() < most);
    }
}
