use super::computed::{Computed, MemoKey};
use super::elements::{At, Elements};
use super::media::Screen;
use super::parts::is_part;
use super::selector::{Element, Generated};
use super::sheet::Declarations;
use super::styles::{Match, Styles};
use super::tokens::{Scanner, print};
use crate::error::{limit, run};
use crate::{AppError, MAX_CSS_EFFECTS};
use serde::Deserialize;
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

const THEME: &[(&str, &str, &str)] = &[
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
    pub ratio: f64,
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
            ratio: 1.0,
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

pub struct Pass<'s, 't> {
    pub styles: &'s Styles,
    pub elements: &'t Elements<'t>,
    pub screen: Screen,
    pub root_size: f64,
    pub memo: HashMap<MemoKey, Rc<Computed>>,
    pub inline: HashMap<String, Declarations>,
    pub table: Vec<Json>,
    pub bytes: usize,
    pub expanded: usize,
    canvases: Vec<Json>,
    effects: usize,
    live: usize,
}

pub fn style(styles: &Styles, root: &Json, around: &Surroundings) -> Result<Json, AppError> {
    let page = json!({"type": "html", "props": {}, "children": [root]});
    let elements = Elements::new(&page, around);
    let mut pass = Pass {
        styles,
        elements: &elements,
        screen: Screen {
            width: around.width,
            height: around.height,
            dark: around.dark,
            reduced: around.reduced,
        },
        root_size: 16.0,
        memo: HashMap::new(),
        inline: HashMap::new(),
        table: Vec::new(),
        bytes: 0,
        expanded: 0,
        canvases: Vec::new(),
        effects: 0,
        live: 0,
    };
    let theme = THEME.iter().map(|(name, light, dark)| {
        let usual = if around.dark { dark } else { light };
        let given = around.theme.get(*name).map_or(*usual, String::as_str);
        let tokens = Scanner::new(given).until(&[]).unwrap_or_default();
        (format!("--liquid-{name}"), Rc::new(tokens))
    });
    let mut tree = pass.element(0, &Computed::base(theme.collect()))?;
    if pass.effects > MAX_CSS_EFFECTS {
        return Err(limit(format!(
            "the App view uses filter, backdrop-filter, mix-blend-mode or mask-image on {} elements; at most {MAX_CSS_EFFECTS} can",
            pass.effects
        )));
    }
    tree["css"] = json!({"styles": pass.table, "fonts": styles.fonts, "canvases": pass.canvases});
    Ok(tree)
}

impl Pass<'_, '_> {
    fn element(&mut self, index: usize, parent: &Computed) -> Result<Json, AppError> {
        let node = &self.elements.nodes[index];
        let live = self.live;
        let computed = self.styled(index, None, parent)?;
        if index == 0 {
            self.root_size = computed.size;
        }
        let props = node.json["props"].as_object();
        if node.json["type"] == "canvas" {
            let variables = computed.variables.iter();
            let variables: Map<String, Json> = variables
                .map(|(name, value)| (name.clone(), json!(print(value))))
                .collect();
            self.canvases.push(json!(variables));
        }
        let now = node.json["now"].as_object();
        let props: Map<String, Json> = (props.into_iter().flatten())
            .filter(|(name, _)| !matches!(name.as_str(), "className" | "style"))
            .chain(now.into_iter().flatten().filter(|(name, _)| *name != "is"))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let mut children = Vec::new();
        if let Some(before) = self.generated(index, Generated::Before, "::before", &computed)? {
            children.push(before);
        }
        let (mut inner, mut parts) = (node.children.iter(), node.parts.iter());
        let details = node.tag == "details";
        let shut = details && node.json["now"]["open"] != true;
        let front = children.len();
        let mut summed = false;
        for child in node.json["children"].as_array().into_iter().flatten() {
            let next = match child["type"].as_str() {
                Some(tag) if is_part(tag) => parts.next(),
                Some(_) => inner.next(),
                None if shut => continue,
                None => {
                    children.push(child.clone());
                    continue;
                }
            };
            let mut made = self.element(next.copied().unwrap_or(index), &computed)?;
            if details && !summed && child["type"] == "summary" {
                summed = true;
                children.insert(front, made);
                continue;
            }
            if shut {
                made["off"] = json!(true);
            }
            children.push(made);
        }
        if let Some(after) = self.generated(index, Generated::After, "::after", &computed)? {
            children.push(after);
        }
        let mut made = json!({"type": node.tag, "id": index, "s": computed.id, "props": props, "children": children});
        if is_part(node.tag) {
            made["id"] = Json::Null;
        }
        let states = self.styles.sensitive(At(self.elements, index));
        if states != 0 {
            made["d"] = json!(states);
        }
        if matches!(node.tag, "input" | "textarea") {
            let hint = self.styled(index, Some(Generated::Placeholder), &computed)?;
            made["ph"] = json!(hint.id);
        }
        if !self.matched(index, Some(Generated::Marker)).is_empty() {
            let marker = self.styled(index, Some(Generated::Marker), &computed)?;
            made["mk"] = json!([marker.id, self.words(index, &marker)]);
        }
        if node.json["now"]["modal"].is_number() {
            let backdrop = self.styled(index, Some(Generated::Backdrop), &computed)?;
            made["bd"] = json!(backdrop.id);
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

    fn styled(
        &mut self,
        index: usize,
        generated: Option<Generated>,
        parent: &Computed,
    ) -> Result<Rc<Computed>, AppError> {
        let computed = self.computed(index, generated, parent)?;
        self.effects += usize::from(computed.costly());
        self.live += usize::from(computed.has_effect("backdrop-filter"));
        Ok(computed)
    }

    fn drawable(&self, index: usize, computed: &Computed) -> Result<(), AppError> {
        let shadowed = |name: &str| {
            let value = computed.values.get(name);
            value.is_some_and(|value| value.to_string().contains("\"drop-shadow\""))
        };
        let (name, shown) = if computed.masks() {
            ("mask-image", "mask-image")
        } else if computed.blends() {
            ("mix-blend-mode", "mix-blend-mode")
        } else if shadowed("filter") || shadowed("animation-frames") {
            ("filter", "filter: drop-shadow()")
        } else {
            return Ok(());
        };
        let tag = self.elements.nodes[index].tag;
        let matched = self.matched(index, None);
        let mut declarations = matched.iter().rev().map(|held| &held.declaration);
        let place = declarations
            .find(|held| held.name.ends_with(name))
            .map_or_else(
                || format!("the style of <{tag}>"),
                |held| held.place.clone(),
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
            self.elements.nodes[index].tag,
            "input" | "textarea" | "img" | "canvas"
        ) {
            return Ok(None);
        }
        let matched = self.matched(index, Some(which));
        if matched.is_empty() {
            return Ok(None);
        }
        let computed = self.styled(index, Some(which), parent)?;
        let Some(text) = self.words(index, &computed) else {
            return Ok(None);
        };
        let children = if text.is_empty() {
            json!([])
        } else {
            json!([text])
        };
        Ok(Some(
            json!({"type": name, "s": computed.id, "props": {}, "children": children}),
        ))
    }

    fn words(&self, index: usize, computed: &Computed) -> Option<String> {
        let parts = computed.values.get("content").and_then(Json::as_array)?;
        let at = At(self.elements, index);
        let words = parts.iter().map(|part| match part["attr"].as_str() {
            Some(name) => at.attribute(name).unwrap_or_default(),
            None => part.as_str().unwrap_or("").to_owned(),
        });
        Some(words.collect())
    }

    pub fn matched(&self, index: usize, generated: Option<Generated>) -> Vec<Match> {
        let node = &self.elements.nodes[index];
        let tag = node.tag.to_ascii_lowercase();
        let tags = [tag.as_str(), "body"];
        let tags = if index == 0 { &tags[..] } else { &tags[..1] };
        let at = At(self.elements, index);
        self.styles
            .matched(at, tags, &node.classes, generated, self.screen)
    }
}
