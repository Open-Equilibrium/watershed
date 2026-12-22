use super::computed::{Computed, MemoKey};
use super::container::Held;
use super::counting::Counting;
use super::elements::{At, Elements, Guise};
use super::font_face::Descriptors;
use super::letter::out_of_flow;
use super::media::Screen;
use super::parts::is_part;
use super::property::{INHERITED, longhands};
use super::selector::{Element, Generated, closest};
use super::sheet::Declarations;
use super::styles::{Match, Origin, Styles};
use super::tokens::{Scanner, print};
use super::value::Metrics;
use crate::error::{limit, run};
use crate::{AppError, MAX_CSS_EFFECTS, MAX_CSS_SEARCHES};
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
    pub contrast: bool,
    pub inverted: bool,
    pub scale: f64,
    pub containers: BTreeMap<u32, (f64, f64)>,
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
            contrast: false,
            inverted: false,
            scale: 1.0,
            containers: BTreeMap::new(),
            theme: BTreeMap::new(),
            hover: BTreeSet::new(),
            active: BTreeSet::new(),
            focus: None,
            keyboard: false,
        }
    }
}

pub struct Around<'a> {
    pub screen: Screen,
    pub containers: &'a [Held],
}

pub struct Pass<'s, 't> {
    pub styles: &'s Styles,
    pub elements: &'t Elements<'t>,
    pub screen: Screen,
    pub root: Metrics,
    pub memo: HashMap<MemoKey, Rc<Computed>>,
    pub inline: HashMap<String, Declarations>,
    pub table: Vec<Json>,
    pub bytes: usize,
    pub expanded: usize,
    pub notes: Vec<String>,
    pub at: usize,
    pub containers: Vec<Held>,
    pub letter: Option<usize>,
    pub copying: Vec<usize>,
    counting: Counting,
    sizes: &'t BTreeMap<u32, (f64, f64)>,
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
            contrast: around.contrast,
            inverted: around.inverted,
            scale: around.scale,
        },
        root: Metrics::default(),
        memo: HashMap::new(),
        inline: HashMap::new(),
        table: Vec::new(),
        bytes: 0,
        expanded: 0,
        notes: Vec::new(),
        at: 0,
        containers: Vec::new(),
        letter: None,
        copying: Vec::new(),
        counting: Counting::default(),
        sizes: &around.containers,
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
    let mut tree = pass.element(0, &Computed::base(theme.collect(), around.scale))?;
    if pass.effects > MAX_CSS_EFFECTS {
        return Err(limit(format!(
            "the App view uses filter, backdrop-filter, mix-blend-mode or mask-image on {} elements; at most {MAX_CSS_EFFECTS} can",
            pass.effects
        )));
    }
    if elements.searches.get() == 0 {
        return Err(limit(format!(
            "the App's :has() and :nth-child(… of …) look at more than {MAX_CSS_SEARCHES} elements"
        )));
    }
    let fonts: Vec<_> = styles.fonts.iter().map(Descriptors::json).collect();
    tree["css"] = json!({"styles": pass.table, "scale": around.scale, "fonts": fonts, "canvases": pass.canvases, "notes": pass.notes});
    Ok(tree)
}

impl Pass<'_, '_> {
    pub fn element(&mut self, index: usize, parent: &Computed) -> Result<Json, AppError> {
        let node = &self.elements.nodes[index];
        let live = self.live;
        let html = if index == 0 {
            self.elements.guise.set(Guise::Html);
            let html = self.computed(index, None, parent)?;
            self.elements.guise.set(Guise::Both);
            let by = html.zoom;
            self.root = html.face.metrics(html.size / by, html.line / by);
            Some(html)
        } else {
            None
        };
        let parent = html.as_deref().unwrap_or(parent);
        let computed = self.styled(index, None, parent)?;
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
        if node.tag == "meter" {
            let look = computed.values.get("appearance").and_then(Json::as_str);
            let native = matches!(look, Some("auto" | "dark"));
            self.elements.native.set(native.then_some(index));
        }
        self.stands(index, &computed)?;
        let held = self.containers.len();
        let letter = self.heads(index, &computed);
        self.contain(index, &computed);
        let gone = computed
            .values
            .get("display")
            .is_some_and(|display| display == "none");
        self.counting.hidden += usize::from(gone);
        self.count(index, &computed);
        self.counting.enter();
        let marker = if self.matched(index, Some(Generated::Marker)).is_empty() {
            None
        } else {
            let marker = self.styled(index, Some(Generated::Marker), &computed)?;
            Some(json!([marker.id, self.words(index, &marker)]))
        };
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
                    children.extend(self.lettered(child, &computed)?);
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
        if node.tag == "use" {
            children = self.copied(index, &computed)?.into_iter().collect();
        }
        if let Some(after) = self.generated(index, Generated::After, "::after", &computed)? {
            children.push(after);
        }
        self.containers.truncate(held);
        if let Some(letter) = letter {
            self.letter = letter;
        }
        self.counting.leave();
        self.counting.hidden -= usize::from(gone);
        let mut made = json!({"type": node.tag, "id": index, "s": computed.id, "props": props, "children": children});
        let contains = computed
            .values
            .get("container-type")
            .and_then(Json::as_array);
        if contains.is_some_and(|kinds| kinds.iter().any(|kind| kind != "normal")) {
            made["ct"] = json!(true);
        }
        let states = self.styles.sensitive(At(self.elements, index));
        if is_part(node.tag) && states == 0 {
            made["id"] = Json::Null;
        }
        if states != 0 {
            made["d"] = json!(states);
        }
        if matches!(node.tag, "input" | "textarea") {
            let hint = self.styled(index, Some(Generated::Placeholder), &computed)?;
            made["ph"] = json!(hint.id);
        }
        if let Some(marker) = marker {
            made["mk"] = marker;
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

    fn count(&mut self, index: usize, computed: &Computed) {
        let node = &self.elements.nodes[index];
        let props = &node.json["props"];
        let whole = |value: &Json| match value {
            Json::String(text) => text.trim().parse::<f64>().ok(),
            value => value.as_f64(),
        };
        let back = props["reversed"] == true;
        let list = matches!(node.tag, "ol" | "ul" | "menu").then(|| {
            let items = node.children.iter();
            let items = items
                .filter(|child| self.elements.nodes[**child].tag == "li")
                .count();
            let first = whole(&props["start"]).unwrap_or(if back { items as f64 } else { 1.0 });
            if back { first + 1.0 } else { first - 1.0 }
        });
        let item = computed
            .values
            .get("display")
            .is_some_and(|display| display == "list-item");
        let falls = || {
            let parent = At(self.elements, index).parent();
            parent.is_some_and(|parent| {
                self.elements.nodes[parent.1].json["props"]["reversed"] == true
            })
        };
        let item = item.then(|| (if falls() { -1.0 } else { 1.0 }, whole(&props["value"])));
        self.counting.count(&computed.values, list, item);
    }

    fn contain(&mut self, index: usize, computed: &Computed) {
        let words = |name: &str| {
            let held = computed.values.get(name).and_then(Json::as_array);
            let held = held.into_iter().flatten().filter_map(Json::as_str);
            held.map(str::to_owned).collect::<Vec<_>>()
        };
        let kinds = words("container-type");
        let whole = kinds.iter().any(|kind| kind == "size");
        let across = whole || kinds.iter().any(|kind| kind == "inline-size");
        if !across && !self.styles.contained {
            return;
        }
        let id = u32::try_from(index).unwrap_or(u32::MAX);
        let usual = self.containers.iter().rev().find(|held| held.sides.0);
        let usual = usual.map_or((self.screen.width, self.screen.height), |held| held.size);
        self.containers.push(Held {
            names: words("container-name"),
            sides: (across, whole),
            size: self.sizes.get(&id).copied().unwrap_or(usual),
            variables: computed.variables.clone(),
        });
    }

    pub fn styled(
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

    fn stands(&self, index: usize, computed: &Computed) -> Result<(), AppError> {
        let node = &self.elements.nodes[index];
        let mode = computed.word("writing-mode");
        let ranges = node.tag == "input" && node.json["props"]["type"] == "range";
        let ranges = ranges || is_part(node.tag);
        if !mode.starts_with("vertical") || ranges || computed.word("display") == "none" {
            return Ok(());
        }
        let kind = node.json["props"]["type"].as_str().unwrap_or("text");
        let field = match node.tag {
            "input" => !matches!(kind, "checkbox" | "radio" | "button" | "submit" | "reset"),
            "textarea" | "select" | "progress" | "meter" => true,
            tag => tag.starts_with(|first: char| first.is_ascii_uppercase()),
        };
        let columned = ["column-count", "column-width"];
        let numbered = |name: &&str| computed.values.get(*name).is_some_and(Json::is_number);
        let why = if mode == "vertical-lr" {
            "vertical-lr works only on <input type=\"range\">; use vertical-rl".to_owned()
        } else if field {
            format!(
                "vertical-rl does not work on <{}>; set writing-mode: horizontal-tb on it",
                node.tag
            )
        } else if computed.word("display").contains("table") {
            "vertical-rl does not work on a table; use display: grid".to_owned()
        } else if columned.iter().any(numbered) {
            "vertical-rl does not work with columns; use display: grid".to_owned()
        } else if computed.word("display") == "list-item"
            && computed.word("list-style-type") != "none"
        {
            "vertical-rl does not draw list markers; set list-style: none".to_owned()
        } else {
            return Ok(());
        };
        let place = self.place(index, "writing-mode");
        Err(run(format!("{place}: writing-mode: {why}")))
    }

    fn place(&self, index: usize, name: &str) -> String {
        let mut at = Some(At(self.elements, index));
        while let Some(element) = at {
            let matched = self.matched(element.1, None);
            let mut declarations = matched.iter().rev().map(|held| &held.declaration);
            if let Some(held) = declarations.find(|held| held.name.ends_with(name)) {
                return held.place.clone();
            }
            at = element.parent();
        }
        format!("the style of <{}>", self.elements.nodes[index].tag)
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
        } else if computed.refers("filter") {
            ("filter", "filter: url()")
        } else if computed.refers("clip-path") {
            ("clip-path", "clip-path: url()")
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
        self.counting.count(&computed.values, None, None);
        let Some(text) = self.words(index, &computed) else {
            return Ok(None);
        };
        let children = match which {
            _ if text.is_empty() => Vec::new(),
            Generated::Before | Generated::After if !out_of_flow(&computed) => {
                self.lettered(&json!(text), &computed)?
            }
            _ => vec![json!(text)],
        };
        Ok(Some(
            json!({"type": name, "s": computed.id, "props": {}, "children": children}),
        ))
    }

    fn words(&mut self, index: usize, computed: &Computed) -> Option<String> {
        let spoken = || closest(At(self.elements, index), "lang");
        let text = self.counting.words(&computed.values, &spoken)?;
        self.bytes += text.len();
        Some(text)
    }

    pub fn matched(&self, index: usize, generated: Option<Generated>) -> Vec<Match> {
        let node = &self.elements.nodes[index];
        let tag = node.tag.to_ascii_lowercase();
        let tags = [tag.as_str(), "body"];
        let tags = if index == 0 { &tags[..] } else { &tags[..1] };
        let at = At(self.elements, index);
        let around = Around {
            screen: self.screen,
            containers: &self.containers,
        };
        let found = || {
            self.styles
                .matched(at, tags, &node.classes, generated, &around)
        };
        let both = found();
        if index != 0 || generated.is_some() || self.elements.guise.get() != Guise::Both {
            return both;
        }
        self.elements.guise.set(Guise::Body);
        let body = found();
        self.elements.guise.set(Guise::Both);
        let ids: BTreeSet<_> = body.iter().map(|held| held.declaration.id).collect();
        let outer = both
            .into_iter()
            .filter(|held| !ids.contains(&held.declaration.id) && !descends(&held.declaration.name))
            .map(|held| Match {
                important: false,
                origin: held.origin.min(Origin::Attribute),
                ..held
            });
        outer.chain(body).collect()
    }
}

fn descends(name: &str) -> bool {
    name.starts_with("--")
        || name == "zoom"
        || longhands(name).is_some_and(|names| names.iter().any(|name| INHERITED.contains(name)))
}
