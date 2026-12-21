use super::colour::{self, Rgba};
use super::property::{INHERITED, Props, declare, longhands};
use super::selector::{Element, Generated, Selector};
use super::sheet::{
    Declaration, Ids, Keyframes, Rule, Screen, Sheet, is_wide, parse, step_ease, uses_variable,
};
use super::tokens::{Scanner, Token, trimmed};
use super::value::Context;
use crate::error::{limit, run};
use crate::{AppError, MAX_CSS_EFFECTS, MAX_CSS_VARIABLE_TOKENS};
use serde::Deserialize;
use serde_json::{Map, Value as Json, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

const AGENT: &str = include_str!("agent.css");
const PAINTED: &[&str] = &[
    "fill",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-dasharray",
    "stroke-dashoffset",
    "fill-opacity",
    "stroke-opacity",
    "fill-rule",
    "opacity",
    "text-anchor",
    "font-size",
    "font-weight",
    "font-family",
    "stop-color",
    "stop-opacity",
];

pub const THEME: &[(&str, &str, &str)] = &[
    ("accent", "#0e7490", "#22d3ee"),
    ("text", "#1c1c1e", "#ececee"),
    ("text-muted", "#63636b", "#a0a0a8"),
    ("background", "#ffffff", "#17171a"),
    ("surface", "#f6f6f7", "#212125"),
    ("border", "#dcdce0", "#38383e"),
    ("success", "#15803d", "#4ade80"),
    ("warning", "#b45309", "#fbbf24"),
    ("danger", "#b91c1c", "#f87171"),
    ("data1", "#2563eb", "#60a5fa"),
    ("data2", "#c2410c", "#fb923c"),
    ("data3", "#7c3aed", "#a78bfa"),
];

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct Surroundings {
    pub width: f64,
    pub height: f64,
    pub dark: bool,
    pub reduced: bool,
    pub theme: BTreeMap<String, String>,
    pub hover: BTreeSet<u32>,
    pub active: BTreeSet<u32>,
    pub focus: Option<u32>,
    pub keyboard: bool,
}

impl Default for Surroundings {
    fn default() -> Self {
        Self {
            width: 800.0,
            height: 600.0,
            dark: false,
            reduced: false,
            theme: BTreeMap::new(),
            hover: BTreeSet::new(),
            active: BTreeSet::new(),
            focus: None,
            keyboard: false,
        }
    }
}

#[derive(Debug, Default)]
pub struct Styles {
    rules: Vec<(bool, Rule)>,
    keyframes: Vec<Keyframes>,
    pub fonts: Vec<Json>,
    index: HashMap<Key, Vec<(usize, usize)>>,
    stateful: Vec<(usize, usize)>,
}

#[derive(Debug, PartialEq, Eq, Hash)]
enum Key {
    Class(String),
    Tag(String),
    Any,
}

impl Styles {
    pub fn new(files: &[(&str, &str)]) -> Result<Self, AppError> {
        let mut ids = Ids(0);
        let mut styles = Self::default();
        styles.add(true, parse("liquid.css", AGENT, &mut ids)?);
        for (path, source) in files {
            styles.add(false, parse(path, source, &mut ids)?);
        }
        for (rule, (_, held)) in styles.rules.iter().enumerate() {
            for (selector, found) in held.selectors.iter().enumerate() {
                let key = match (found.class(), found.tag()) {
                    (Some(class), _) => Key::Class(class.to_owned()),
                    (None, Some(tag)) => Key::Tag(tag.to_owned()),
                    (None, None) => Key::Any,
                };
                styles.index.entry(key).or_default().push((rule, selector));
                if found.stateful() {
                    styles.stateful.push((rule, selector));
                }
            }
        }
        Ok(styles)
    }

    fn add(&mut self, agent: bool, sheet: Sheet) {
        self.rules
            .extend(sheet.rules.into_iter().map(|rule| (agent, rule)));
        self.keyframes.extend(sheet.keyframes);
        self.fonts.extend(sheet.fonts);
    }

    pub fn urls(files: &[(&str, &str)]) -> Result<Vec<(String, String)>, AppError> {
        let mut ids = Ids(0);
        let mut urls = Vec::new();
        for (path, source) in files {
            urls.extend(parse(path, source, &mut ids)?.urls);
        }
        Ok(urls)
    }

    pub fn is_empty(&self) -> bool {
        self.rules.iter().all(|(agent, _)| *agent)
    }

    fn selector(&self, (rule, selector): (usize, usize)) -> &Selector {
        &self.rules[rule].1.selectors[selector]
    }
}

struct Node<'t> {
    json: &'t Json,
    tag: &'t str,
    classes: Vec<&'t str>,
    parent: Option<usize>,
    previous: Option<usize>,
    children: Vec<usize>,
    index: usize,
}

struct Arena<'t> {
    nodes: Vec<Node<'t>>,
    around: &'t Surroundings,
    within: BTreeSet<usize>,
}

#[derive(Clone, Copy)]
struct At<'a, 't>(&'a Arena<'t>, usize);

impl<'t> At<'_, 't> {
    fn node(&self) -> &Node<'t> {
        &self.0.nodes[self.1]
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
        match &self.node().json["props"][name] {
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

    fn is_empty(self) -> bool {
        let children = self.node().json["children"].as_array();
        children.is_none_or(Vec::is_empty)
    }
}

impl<'t> Arena<'t> {
    fn new(root: &'t Json, around: &'t Surroundings) -> Self {
        let mut arena = Self {
            nodes: Vec::new(),
            around,
            within: BTreeSet::new(),
        };
        arena.add(root, None, None, 0);
        let mut at = around
            .focus
            .map(|focus| focus as usize)
            .filter(|focus| *focus < arena.nodes.len());
        while let Some(index) = at {
            arena.within.insert(index);
            at = arena.nodes[index].parent;
        }
        arena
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

type Customs = Rc<BTreeMap<String, Rc<Vec<Token>>>>;

struct Computed {
    values: BTreeMap<&'static str, Json>,
    customs: Customs,
    size: f64,
    colour: Rgba,
    id: usize,
}

type Matched = Vec<(bool, u8, u32, Rc<Declaration>)>;

type MemoKey = (usize, Vec<u32>, String);

struct Pass<'s, 't> {
    styles: &'s Styles,
    arena: &'t Arena<'t>,
    screen: Screen,
    root_size: f64,
    memo: HashMap<MemoKey, Rc<Computed>>,
    inline: RefCell<HashMap<String, Rc<Vec<Rc<Declaration>>>>>,
    table: Vec<Json>,
    effects: usize,
    live: usize,
}

pub fn style(styles: &Styles, root: &Json, around: &Surroundings) -> Result<Json, AppError> {
    let page = json!({"type": "html", "props": {}, "children": [root]});
    let arena = Arena::new(&page, around);
    let screen = Screen {
        width: around.width,
        height: around.height,
        dark: around.dark,
        reduced: around.reduced,
    };
    let mut pass = Pass {
        styles,
        arena: &arena,
        screen,
        root_size: 16.0,
        memo: HashMap::new(),
        inline: RefCell::default(),
        table: Vec::new(),
        effects: 0,
        live: 0,
    };
    let customs: BTreeMap<String, Rc<Vec<Token>>> = THEME
        .iter()
        .map(|(name, light, dark)| {
            let chosen = if around.dark { dark } else { light };
            let given = around.theme.get(*name).map_or(*chosen, String::as_str);
            let tokens = Scanner::new(given).until(&[]).unwrap_or_default();
            (format!("--liquid-{name}"), Rc::new(tokens))
        })
        .collect();
    let base = Computed {
        values: BTreeMap::new(),
        customs: Rc::new(customs),
        size: 16.0,
        colour: [0.0, 0.0, 0.0, 1.0],
        id: usize::MAX,
    };
    let mut tree = pass.element(0, &base)?;
    if pass.effects > MAX_CSS_EFFECTS {
        return Err(limit(format!(
            "the App view uses filter, backdrop-filter, mix-blend-mode or mask-image on {} elements; at most {MAX_CSS_EFFECTS} can",
            pass.effects
        )));
    }
    tree["css"] = json!({"styles": pass.table, "fonts": styles.fonts});
    Ok(tree)
}

impl Pass<'_, '_> {
    fn element(&mut self, index: usize, parent: &Computed) -> Result<Json, AppError> {
        let node = &self.arena.nodes[index];
        let live = self.live;
        let computed = self.computed(index, None, parent)?;
        if index == 0 {
            self.root_size = computed.size;
        }
        let props = node.json["props"].as_object();
        let props: Map<String, Json> = props
            .into_iter()
            .flatten()
            .filter(|(name, _)| !matches!(name.as_str(), "className" | "style"))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let mut children = Vec::new();
        if let Some(before) = self.generated(index, Generated::Before, "::before", &computed)? {
            children.push(before);
        }
        let mut inner = node.children.iter();
        for child in node.json["children"].as_array().into_iter().flatten() {
            children.push(match child["type"].is_string() {
                true => {
                    let next = inner.next().copied().unwrap_or(index);
                    self.element(next, &computed)?
                }
                false => child.clone(),
            });
        }
        if let Some(after) = self.generated(index, Generated::After, "::after", &computed)? {
            children.push(after);
        }
        let mut made = json!({"type": node.tag, "id": index, "s": computed.id, "props": props, "children": children});
        let at = At(self.arena, index);
        let states = self.styles.stateful.iter().fold(0, |all, place| {
            all | self.styles.selector(*place).sensitive(at)
        });
        if states != 0 {
            made["d"] = json!(states);
        }
        if matches!(node.tag, "input" | "textarea") {
            let hint = self.computed(index, Some(Generated::Placeholder), &computed)?;
            made["ph"] = json!(hint.id);
        }
        let component = node
            .tag
            .starts_with(|first: char| first.is_ascii_uppercase());
        if component || matches!(node.tag, "input" | "textarea" | "select") {
            self.live += 1;
        }
        if self.live > live {
            self.drawable(index, &computed)?;
        }
        Ok(made)
    }

    fn drawable(&self, index: usize, computed: &Computed) -> Result<(), AppError> {
        let values = &computed.values;
        let shadowed = |name: &str| {
            values
                .get(name)
                .is_some_and(|value| value.to_string().contains("\"drop-shadow\""))
        };
        let (name, shown) = if values.get("mask-image").is_some_and(Json::is_object) {
            ("mask-image", "mask-image")
        } else if values
            .get("mix-blend-mode")
            .is_some_and(|mode| mode != "normal")
        {
            ("mix-blend-mode", "mix-blend-mode")
        } else if shadowed("filter") || shadowed("animation-frames") {
            ("filter", "filter: drop-shadow()")
        } else {
            return Ok(());
        };
        let tag = self.arena.nodes[index].tag;
        let matched = self.matched(index, None);
        let place = matched
            .iter()
            .rev()
            .find(|entry| entry.3.name.ends_with(name))
            .map_or_else(
                || format!("the style of <{tag}>"),
                |entry| entry.3.place.clone(),
            );
        Err(run(format!(
            "{place}: {shown} does not work on <{tag}>, because it is or contains a form field, a Liquid component or backdrop-filter; put it on an element without them, for example a decoration behind"
        )))
    }

    fn generated(
        &mut self,
        index: usize,
        which: Generated,
        name: &str,
        parent: &Computed,
    ) -> Result<Option<Json>, AppError> {
        if matches!(
            self.arena.nodes[index].tag,
            "input" | "textarea" | "img" | "canvas"
        ) {
            return Ok(None);
        }
        let matched = self.matched(index, Some(which));
        if matched.is_empty() {
            return Ok(None);
        }
        let computed = self.computed(index, Some(which), parent)?;
        let Some(parts) = computed.values.get("content").and_then(Json::as_array) else {
            return Ok(None);
        };
        let at = At(self.arena, index);
        let text: String = parts
            .iter()
            .map(|part| match part["attr"].as_str() {
                Some(name) => at.attribute(name).unwrap_or_default(),
                None => part.as_str().unwrap_or("").to_owned(),
            })
            .collect();
        let children = if text.is_empty() {
            json!([])
        } else {
            json!([text])
        };
        Ok(Some(
            json!({"type": name, "s": computed.id, "props": {}, "children": children}),
        ))
    }

    fn matched(&self, index: usize, generated: Option<Generated>) -> Matched {
        let node = &self.arena.nodes[index];
        let at = At(self.arena, index);
        let tag = node.tag.to_ascii_lowercase();
        let mut keys = vec![Key::Any, Key::Tag(tag)];
        if index == 0 {
            keys.push(Key::Tag("body".into()));
        }
        keys.extend(
            node.classes
                .iter()
                .map(|class| Key::Class((*class).to_owned())),
        );
        let mut found: Matched = Vec::new();
        let mut places: BTreeMap<usize, u32> = BTreeMap::new();
        for place in keys
            .iter()
            .filter_map(|key| self.styles.index.get(key))
            .flatten()
        {
            let selector = self.styles.selector(*place);
            if selector.generated == generated && selector.matches(at, false) {
                let held = places.entry(place.0).or_insert(0);
                *held = (*held).max(selector.specificity);
            }
        }
        for (rule, specificity) in places {
            let (agent, rule) = &self.styles.rules[rule];
            if rule.media.iter().all(|media| media.holds(self.screen)) {
                let origin = if *agent { 0 } else { 2 };
                found.extend(rule.declarations.iter().map(|declaration| {
                    (
                        declaration.important,
                        origin,
                        specificity,
                        declaration.clone(),
                    )
                }));
            }
        }
        found.sort_by_key(|(important, origin, specificity, declaration)| {
            (*important, *origin, *specificity, declaration.id)
        });
        found
    }

    fn computed(
        &mut self,
        index: usize,
        generated: Option<Generated>,
        parent: &Computed,
    ) -> Result<Rc<Computed>, AppError> {
        let mut matched = self.matched(index, generated);
        let node = &self.arena.nodes[index];
        let mut text = String::new();
        if generated.is_none() {
            for name in PAINTED {
                let camel = camel(name);
                let value = &node.json["props"][camel.as_str()];
                match value {
                    Json::String(value) => text.push_str(&format!("{name}:{value};")),
                    Json::Number(value) => text.push_str(&format!("{name}:{value};")),
                    _ => {}
                }
            }
            if !text.is_empty() {
                let hints = self.inline(&text, node.tag)?;
                let start = matched.partition_point(|entry| entry.1 == 0 && !entry.0);
                matched.splice(
                    start..start,
                    hints.iter().map(|hint| (false, 1, 0, hint.clone())),
                );
            }
            let inline: String = node.json["props"]["style"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(name, value)| format!("{name}:{};", value.as_str().unwrap_or_default()))
                .collect();
            if !inline.is_empty() {
                let declarations = self.inline(&inline, node.tag)?;
                let start = matched.partition_point(|entry| !entry.0);
                matched.splice(
                    start..start,
                    declarations.iter().map(|held| (false, 3, 0, held.clone())),
                );
                text.push('|');
                text.push_str(&inline);
            }
        }
        let key = (
            parent.id,
            matched.iter().map(|entry| entry.3.id).collect::<Vec<_>>(),
            text,
        );
        let known = self.memo.get(&key).cloned();
        let computed = match known {
            Some(known) => known,
            None => {
                let mut computed = self.compute(&matched, parent)?;
                computed.id = self.table.len();
                self.table.push(json!(computed.values));
                let computed = Rc::new(computed);
                self.memo.insert(key, computed.clone());
                computed
            }
        };
        let values = &computed.values;
        let filters = |name: &str| {
            values
                .get(name)
                .and_then(Json::as_array)
                .is_some_and(|list| !list.is_empty())
        };
        let glass = filters("backdrop-filter");
        let heavy = glass || filters("filter");
        let blended = values
            .get("mix-blend-mode")
            .is_some_and(|mode| mode != "normal");
        let masked = values.get("mask-image").is_some_and(Json::is_object);
        self.effects += usize::from(heavy || blended || masked);
        self.live += usize::from(glass);
        Ok(computed)
    }

    fn inline(&self, text: &str, tag: &str) -> Result<Rc<Vec<Rc<Declaration>>>, AppError> {
        if let Some(held) = self.inline.borrow().get(text) {
            return Ok(held.clone());
        }
        let place = format!("the style of <{tag}>");
        let mut made = Vec::new();
        let mut scanner = Scanner::new(text);
        loop {
            let name = scanner
                .until(&[':', ';'])
                .map_err(|error| run(format!("{place}: {}", error.message)))?;
            if !scanner.eat(':') {
                break;
            }
            let value = scanner
                .until(&[';'])
                .map_err(|error| run(format!("{place}: {}", error.message)))?;
            scanner.eat(';');
            made.push(Rc::new(Declaration {
                id: u32::MAX,
                name: super::tokens::print(&name),
                value: trimmed(&value).to_vec(),
                important: false,
                folder: String::new(),
                place: place.clone(),
            }));
        }
        let made = Rc::new(made);
        self.inline
            .borrow_mut()
            .insert(text.to_owned(), made.clone());
        Ok(made)
    }

    fn compute(&self, matched: &Matched, parent: &Computed) -> Result<Computed, AppError> {
        let mut customs = parent.customs.clone();
        if matched.iter().any(|entry| entry.3.name.starts_with("--")) {
            let mut own: BTreeMap<String, Rc<Vec<Token>>> = (*customs).clone();
            let declared = matched
                .iter()
                .filter(|entry| entry.3.name.starts_with("--"));
            let mut set = BTreeMap::new();
            for (.., held) in declared {
                own.insert(held.name.clone(), Rc::new(held.value.clone()));
                set.insert(held.name.clone(), held.clone());
            }
            let raw = own.clone();
            for (name, held) in set {
                let budget = &mut MAX_CSS_VARIABLE_TOKENS.clone();
                let mut open = vec![name.clone()];
                let resolved = resolve(&held.value, &raw, &mut open, budget);
                let resolved = resolved
                    .map_err(|message| run(format!("{}: {name}: {message}", held.place)))?;
                own.insert(name, Rc::new(resolved));
            }
            customs = Rc::new(own);
        }
        let mut context = Context {
            em: parent.size,
            rem: self.root_size,
            width: self.screen.width,
            height: self.screen.height,
            dark: self.screen.dark,
            colour: parent.colour,
            folder: String::new(),
        };
        let inherited = parent
            .values
            .iter()
            .filter(|(name, _)| INHERITED.contains(name));
        let mut values: BTreeMap<&'static str, Json> = inherited
            .map(|(name, value)| (*name, value.clone()))
            .collect();
        let (mut size, mut colour) = (parent.size, parent.colour);
        for first in [true, false] {
            for (.., held) in matched {
                let name = held.name.as_str();
                let early = matches!(name, "font" | "font-size" | "color");
                if early != first || name.starts_with("--") {
                    continue;
                }
                if let Some(word) = is_wide(&held.value) {
                    for name in longhands(name).unwrap_or_default() {
                        let inherits =
                            word == "inherit" || (word != "initial" && INHERITED.contains(&name));
                        match parent.values.get(name).filter(|_| inherits) {
                            Some(value) => values.insert(name, value.clone()),
                            None => values.remove(name),
                        };
                    }
                } else {
                    context.folder.clone_from(&held.folder);
                    for (name, value) in self.read(held, &customs, &context)? {
                        values.insert(name, value);
                    }
                }
                if early {
                    size = values
                        .get("font-size")
                        .and_then(Json::as_f64)
                        .unwrap_or(16.0);
                    colour = values
                        .get("color")
                        .and_then(Json::as_str)
                        .and_then(|text| colour::from_hex(text.trim_start_matches('#')))
                        .unwrap_or([0.0, 0.0, 0.0, 1.0]);
                }
            }
            context.em = size;
            context.colour = colour;
        }
        self.animate(&mut values, matched, &customs, &context)?;
        Ok(Computed {
            values,
            customs,
            size,
            colour,
            id: 0,
        })
    }

    fn read(
        &self,
        held: &Declaration,
        customs: &Customs,
        context: &Context,
    ) -> Result<Props, AppError> {
        let mut props = Props::new();
        let outcome = match uses_variable(&held.value) {
            false => declare(&held.name, &held.value, context, &mut props),
            true => resolve(
                &held.value,
                customs,
                &mut Vec::new(),
                &mut MAX_CSS_VARIABLE_TOKENS.clone(),
            )
            .map_err(|message| format!("{}: {message}", held.name))
            .and_then(|value| declare(&held.name, &value, context, &mut props)),
        };
        outcome.map_err(|message| run(format!("{}: {message}", held.place)))?;
        Ok(props)
    }

    fn animate(
        &self,
        values: &mut BTreeMap<&'static str, Json>,
        matched: &Matched,
        customs: &Customs,
        context: &Context,
    ) -> Result<(), AppError> {
        let names = values
            .get("animation-name")
            .and_then(Json::as_array)
            .cloned()
            .unwrap_or_default();
        if names.iter().all(|name| name == "none") {
            values.retain(|name, _| !name.starts_with("animation-"));
            return Ok(());
        }
        let mut all = Vec::new();
        for name in names.iter().filter_map(Json::as_str) {
            if name == "none" {
                all.push(json!([]));
                continue;
            }
            let Some(found) = self
                .styles
                .keyframes
                .iter()
                .rev()
                .find(|frames| frames.name == name)
            else {
                let user = matched
                    .iter()
                    .rev()
                    .find(|entry| entry.3.name.starts_with("animation"));
                let place = user.map_or("the style", |entry| entry.3.place.as_str());
                return Err(run(format!("{place}: no @keyframes rule is named {name}")));
            };
            let mut steps = Vec::new();
            for (offset, declarations) in &found.steps {
                let mut step = Map::new();
                for held in declarations
                    .iter()
                    .filter(|held| !held.name.starts_with("--"))
                {
                    if held.name.starts_with("animation-") {
                        continue;
                    }
                    let inner = Context {
                        folder: held.folder.clone(),
                        ..context.clone()
                    };
                    for (name, value) in self.read(held, customs, &inner)? {
                        step.insert(name.to_owned(), value);
                    }
                }
                steps.push(json!([offset, step, step_ease(declarations)]));
            }
            all.push(json!(steps));
        }
        values.insert("animation-frames", json!(all));
        Ok(())
    }
}

fn resolve(
    value: &[Token],
    customs: &BTreeMap<String, Rc<Vec<Token>>>,
    open: &mut Vec<String>,
    budget: &mut usize,
) -> Result<Vec<Token>, String> {
    let mut made = Vec::new();
    for token in value {
        *budget = budget.checked_sub(1).ok_or_else(|| {
            format!("var() expands to more than {MAX_CSS_VARIABLE_TOKENS} values")
        })?;
        match token {
            Token::Function(name, args) if name == "var" => {
                let args = trimmed(args);
                let Some(Token::Ident(variable)) = args.first() else {
                    return Err("var() needs a name such as var(--gap)".into());
                };
                if open.contains(variable) {
                    return Err(format!("{variable} refers to itself"));
                }
                let fallback = args
                    .iter()
                    .position(|token| *token == Token::Comma)
                    .map(|at| &args[at + 1..]);
                let held = customs.get(variable).map(|held| held.as_slice());
                let Some(found) = held.or(fallback) else {
                    return Err(format!(
                        "{variable} is not defined; define it on :root or give var() a fallback"
                    ));
                };
                open.push(variable.clone());
                made.extend(resolve(trimmed(found), customs, open, budget)?);
                open.pop();
            }
            Token::Function(name, args) => made.push(Token::Function(
                name.clone(),
                resolve(args, customs, open, budget)?,
            )),
            Token::Group(bracket, inner) => made.push(Token::Group(
                *bracket,
                resolve(inner, customs, open, budget)?,
            )),
            token => made.push(token.clone()),
        }
    }
    Ok(made)
}

fn camel(name: &str) -> String {
    let mut parts = name.split('-');
    let mut made = parts.next().unwrap_or("").to_owned();
    for part in parts {
        let (first, rest) = part.split_at(1);
        made.push_str(&first.to_ascii_uppercase());
        made.push_str(rest);
    }
    made
}
