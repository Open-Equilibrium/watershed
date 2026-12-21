use super::cascade::Surroundings;
use super::selector::Element;
use crate::MAX_CSS_SEARCHES;
use serde_json::Value as Json;
use std::cell::Cell;
use std::collections::BTreeSet;

pub struct Node<'t> {
    pub json: &'t Json,
    pub tag: &'t str,
    pub classes: Vec<&'t str>,
    parent: Option<usize>,
    previous: Option<usize>,
    pub children: Vec<usize>,
    index: usize,
}

pub struct Elements<'t> {
    pub nodes: Vec<Node<'t>>,
    around: &'t Surroundings,
    within: BTreeSet<usize>,
    pub searches: Cell<usize>,
}

#[derive(Clone, Copy)]
pub struct At<'a, 't>(pub &'a Elements<'t>, pub usize);

impl<'t> At<'_, 't> {
    fn node(&self) -> &Node<'t> {
        &self.0.nodes[self.1]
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
        let held = self.node().tag;
        held == tag
            || (self.1 == 0 && tag == "body")
            || (held.eq_ignore_ascii_case(tag) && held.is_ascii())
    }

    fn attribute(self, name: &str) -> Option<String> {
        let props = &self.node().json["props"];
        let same = |(key, _): &(&String, &Json)| {
            key.eq_ignore_ascii_case(match name {
                "class" => "className",
                "for" => "htmlFor",
                name => name,
            })
        };
        let held = props.as_object().and_then(|props| props.iter().find(same));
        match held?.1 {
            Json::String(text) => Some(text.clone()),
            Json::Number(number) => Some(number.to_string()),
            Json::Bool(true) => Some(String::new()),
            _ => None,
        }
    }

    fn has_class(self, name: &str) -> bool {
        self.node().classes.contains(&name)
    }

    fn states(self) -> u8 {
        let (id, around) = (self.1 as u32, self.0.around);
        let focused = around.focus == Some(id);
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

    fn parent(self) -> Option<Self> {
        self.node().parent.map(|parent| At(self.0, parent))
    }

    fn previous(self) -> Option<Self> {
        self.node().previous.map(|previous| At(self.0, previous))
    }

    fn place(self, end: bool, typed: bool) -> i64 {
        let siblings = self.siblings();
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

    fn is_link(self) -> bool {
        matches!(self.node().tag, "a" | "area") && !self.node().json["props"]["href"].is_null()
    }

    fn may_search(self) -> bool {
        let left = self.0.searches.get();
        self.0.searches.set(left.saturating_sub(1));
        left > 0
    }

    fn is_empty(self) -> bool {
        let children = self.node().json["children"].as_array();
        children.is_none_or(Vec::is_empty)
    }
}

impl<'t> Elements<'t> {
    pub fn new(root: &'t Json, around: &'t Surroundings) -> Self {
        let mut elements = Self {
            nodes: Vec::new(),
            around,
            within: BTreeSet::new(),
            searches: Cell::new(MAX_CSS_SEARCHES),
        };
        elements.add(root, None, None, 0);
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
    ) -> usize {
        let id = self.nodes.len();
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
            index,
        });
        let mut last = None;
        for child in json["children"].as_array().into_iter().flatten() {
            if child["type"].is_string() {
                let place = self.nodes[id].children.len();
                let child = self.add(child, Some(id), last, place);
                self.nodes[id].children.push(child);
                last = Some(child);
            }
        }
        id
    }
}
