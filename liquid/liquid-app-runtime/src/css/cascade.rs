use super::computed::{Computed, MemoKey};
use super::container::Held;
use super::counting::{Counting, Own, items};
use super::elements::{At, Elements, Guise};
use super::font_face::Descriptors;
use super::gliding::{Gliding, Moves, Part, glide};
use super::letter::out_of_flow;
use super::media::Screen;
use super::open::Open;
use super::opening::Opening;
use super::parts::is_part;
use super::property::{is_inherited, longhands};
use super::selector::{Element, Generated, closest};
use super::sheet::Declarations;
use super::styles::{Match, Origin, Styles};
use super::tokens::{Scanner, print};
use super::value::Metrics;
use super::variables::Variables;
use super::work::Work;
use crate::error::{limit, run};
use crate::{AppError, MAX_CSS_EFFECTS, MAX_VIEW_DEPTH, MAX_VIEW_NODES, MAX_WORKER_RESPONSE_BYTES};
use serde::Deserialize;
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::iter::once;
use std::rc::Rc;

const THEME: &[(&str, &str, &str)] = &[
    ("accent", "#0052ad", "#3d9bff"),
    ("text", "#1d2026", "#e6e8eb"),
    ("text-muted", "#444950", "#b3b8c0"),
    ("background", "#fefaf0", "#1e2126"),
    ("surface", "#ffffff", "#262a30"),
    ("border", "#e6dfd1", "#2d3138"),
    ("success", "#2f5e44", "#4dab9a"),
    ("warning", "#854400", "#ffa344"),
    ("danger", "#86201e", "#ffb6ae"),
    ("data1", "#0064d2", "#3d9bff"),
    ("data2", "#3d7a58", "#4dab9a"),
    ("data3", "#8a5fad", "#b48ce6"),
];

pub fn page(dark: bool) -> &'static str {
    let page = THEME.iter().find(|(name, ..)| *name == "background");
    page.map_or("", |(_, light, night)| if dark { night } else { light })
}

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
    pub everywhere: bool,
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
            everywhere: false,
        }
    }
}

impl Surroundings {
    pub fn screen(&self) -> Screen {
        Screen {
            width: self.width,
            height: self.height,
            dark: self.dark,
            reduced: self.reduced,
            contrast: self.contrast,
            inverted: self.inverted,
            scale: self.scale,
        }
    }
}

pub struct Around<'a> {
    pub screen: Screen,
    pub containers: &'a [Held],
    pub open: &'a Open<'a>,
}

pub struct Pass<'s, 't> {
    pub styles: &'s Styles,
    pub open: Open<'s>,
    pub elements: &'t Elements<'t>,
    pub screen: Screen,
    pub root: Metrics,
    pub memo: HashMap<MemoKey, Rc<Computed>>,
    pub inline: HashMap<String, Declarations>,
    pub table: Vec<Json>,
    pub bytes: usize,
    pub notes: Vec<String>,
    pub at: usize,
    pub containers: Vec<Held>,
    pub letter: Option<usize>,
    pub opening: Opening,
    pub gliding: Gliding,
    pub part: Option<Generated>,
    pub copying: Vec<usize>,
    pub counting: Counting,
    ahead: HashMap<usize, (usize, Rc<Computed>)>,
    sizes: &'t BTreeMap<u32, (f64, f64)>,
    canvases: Canvases,
    depth: usize,
    copied: usize,
    effects: usize,
    live: usize,
}

#[cfg(test)]
pub fn style(styles: &Styles, root: &Json, around: &Surroundings) -> Result<Json, AppError> {
    style_after(styles, root, around, None)
}

pub fn style_after(
    styles: &Styles,
    root: &Json,
    around: &Surroundings,
    moves: Option<(&mut Moves, f64)>,
) -> Result<Json, AppError> {
    passed(styles, root, around, moves, &mut Work::default()).map(|(tree, _)| tree)
}

pub fn style_alone(
    styles: &Styles,
    root: &Json,
    work: &mut Work,
) -> Result<(Json, usize), AppError> {
    let around = Surroundings {
        theme: [("text".to_owned(), "#000".to_owned())].into(),
        ..Surroundings::default()
    };
    passed(styles, root, &around, None, work)
}

fn passed(
    styles: &Styles,
    root: &Json,
    around: &Surroundings,
    moves: Option<(&mut Moves, f64)>,
    work: &mut Work,
) -> Result<(Json, usize), AppError> {
    let page = json!({"type": "html", "props": {}, "children": [root]});
    let mut elements = Elements::new(&page, around);
    elements.work.follow(work);
    let elements = elements;
    let mut pass = Pass {
        styles,
        elements: &elements,
        open: styles.defined.open(around.screen()),
        screen: around.screen(),
        root: Metrics::default(),
        memo: HashMap::new(),
        inline: HashMap::new(),
        table: Vec::new(),
        bytes: 0,
        notes: Vec::new(),
        at: 0,
        containers: Vec::new(),
        letter: None,
        opening: Opening::default(),
        gliding: Gliding::default(),
        part: None,
        copying: Vec::new(),
        counting: Counting::default(),
        ahead: HashMap::new(),
        sizes: &around.containers,
        canvases: Canvases::default(),
        depth: 0,
        copied: 0,
        effects: 0,
        live: 0,
    };
    let theme = THEME.iter().map(|(name, light, dark)| {
        let usual = if around.dark { dark } else { light };
        let given = around.theme.get(*name).map_or(*usual, String::as_str);
        let tokens = Scanner::new(given).until(&[]).unwrap_or_default();
        (format!("--liquid-{name}").into(), Rc::new(tokens))
    });
    let base = Computed::base(theme.collect(), around.scale);
    let mut tree = pass.element(0, &base)?;
    let crowded = pass.effects > MAX_CSS_EFFECTS;
    if crowded && !around.everywhere {
        return Err(limit(format!(
            "the App view uses filter, backdrop-filter, mix-blend-mode or mask-image on {} elements; at most {MAX_CSS_EFFECTS} can; put one effect on an element around several of them",
            pass.effects
        )));
    }
    elements.work.check()?;
    work.follow(&elements.work);
    let effects = pass.effects;
    let canvases = std::mem::take(&mut pass.canvases);
    if let Some((moves, now)) = moves {
        glide(&mut pass, &mut tree, &base, moves, now);
    }
    let fonts: Vec<_> = styles.defined.fonts.iter().map(Descriptors::json).collect();
    tree["css"] = json!({"styles": pass.table, "scale": around.scale, "fonts": fonts, "canvases": [canvases.maps, canvases.places], "notes": pass.notes});
    if crowded {
        tree["css"]["crowded"] = json!(true);
    }
    Ok((tree, effects))
}

#[derive(Default)]
struct Canvases {
    maps: Vec<Json>,
    places: Vec<usize>,
    known: HashMap<*const Variables, usize>,
    bytes: usize,
}

impl Canvases {
    fn add(&mut self, variables: &Rc<Variables>) -> Result<(), AppError> {
        let next = self.maps.len();
        let at = *self.known.entry(Rc::as_ptr(variables)).or_insert(next);
        self.places.push(at);
        if at < next {
            return Ok(());
        }
        let mut map = Map::new();
        for (name, value) in variables.iter() {
            let value = print(value);
            self.bytes += name.len() + value.len();
            if self.bytes > MAX_WORKER_RESPONSE_BYTES {
                return Err(limit(format!(
                    "the custom properties of the <canvas> elements are over {MAX_WORKER_RESPONSE_BYTES} bytes"
                )));
            }
            map.insert(name.to_string(), json!(value));
        }
        self.maps.push(json!(map));
        Ok(())
    }
}

impl Pass<'_, '_> {
    pub fn again(&mut self, base: &Computed) -> Result<Json, AppError> {
        self.canvases = Canvases::default();
        self.containers.clear();
        self.counting = Counting::default();
        self.ahead.clear();
        self.opening = Opening::default();
        self.letter = None;
        (self.copied, self.live) = (0, 0);
        self.element(0, base)
    }

    pub fn element(&mut self, index: usize, parent: &Computed) -> Result<Json, AppError> {
        self.depth += 1;
        if self.depth > MAX_VIEW_DEPTH + 1 {
            return Err(limit(format!(
                "the App view nests deeper than {MAX_VIEW_DEPTH} elements in its <use>"
            )));
        }
        self.elements.work.check()?;
        if !self.copying.is_empty() {
            self.copied += 1;
            if self.copied > MAX_VIEW_NODES {
                return Err(limit(format!(
                    "the <use> elements of the App view draw more than {MAX_VIEW_NODES} elements"
                )));
            }
        }
        let made = self.made(index, parent);
        self.depth -= 1;
        made
    }

    fn made(&mut self, index: usize, parent: &Computed) -> Result<Json, AppError> {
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
        let heights = match &html {
            Some(html) => Some(self.heights(html)?),
            None => None,
        };
        let parent = html.as_deref().unwrap_or(parent);
        let computed = self.styled(index, None, parent)?;
        self.watch((index, None), &computed);
        let props = node.json["props"].as_object();
        if node.json["type"] == "canvas" {
            self.canvases.add(&computed.variables)?;
        }
        let now = node.json["now"].as_object();
        let named = self.elements.around.everywhere;
        let props: Map<String, Json> = (props.into_iter().flatten())
            .filter(|(name, _)| *name != "style" && (named || *name != "className"))
            .chain(now.into_iter().flatten().filter(|(name, _)| *name != "is"))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        if node.tag == "meter" {
            let look = computed.values.get("appearance").and_then(Json::as_str);
            let native = matches!(look, Some("auto" | "dark"));
            self.elements.native.set(native.then_some(index));
        }
        self.stands(index, &computed)?;
        if computed.word("display") == "ruby-text" && parent.word("display") != "ruby" {
            return Err(run(format!(
                "<{}> gives a reading only straight inside <ruby> without another display: <ruby>漢字<rt>かんじ</rt></ruby>",
                node.tag
            )));
        }
        let held = self.containers.len();
        let letter = self.heads(index, &computed);
        let mut opening = self.opens(index, &computed)?;
        self.contain(index, &computed);
        let gone = computed.word("display") == "none";
        self.counting.hidden += usize::from(gone);
        let mut own = self.own((index, None), &computed);
        if own.list.is_some() && own.first.is_none() {
            let mut total = (-1.0, 0.0);
            self.total((index, None), &computed, &mut total)?;
            own.first = Some(total.0 + total.1);
        }
        let number = self.counting.count(&computed.values, &own);
        let told = is_list(node.tag).then(|| std::mem::take(&mut self.counting.told));
        let marker = if self.matched(index, Some(Generated::Marker)).is_empty() {
            None
        } else {
            let marker = self.styled(index, Some(Generated::Marker), &computed)?;
            Some(json!([marker.id, self.words(index, &marker)?]))
        };
        let mut children = Vec::new();
        self.opening = opening.clone();
        if let Some(before) = self.generated(index, Generated::Before, "::before", &computed)? {
            opening.owner = None;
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
                    let line = opening.line.clone();
                    let words = self.lettered(child, line.as_deref().unwrap_or(&computed))?;
                    children.extend(words);
                    if child.as_str().is_none_or(|text| !text.trim().is_empty()) {
                        opening.owner = None;
                    }
                    continue;
                }
            };
            self.opening = opening.clone();
            opening.owner = None;
            let summary = details && !summed && child["type"] == "summary";
            self.gliding.shut += usize::from(shut && !summary);
            let made = self.element(next.copied().unwrap_or(index), &computed);
            self.gliding.shut -= usize::from(shut && !summary);
            let mut made = made?;
            if summary {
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
        self.opening = opening.clone();
        if let Some(after) = self.generated(index, Generated::After, "::after", &computed)? {
            children.push(after);
        }
        self.containers.truncate(held);
        if let Some(letter) = letter {
            self.letter = letter;
        }
        self.counting.leave();
        self.counting.told = told.unwrap_or(self.counting.told);
        self.counting.hidden -= usize::from(gone);
        let mut made = json!({"type": node.tag, "id": index, "s": computed.id});
        made["props"] = Json::Object(props);
        made["children"] = Json::Array(children);
        if let Some(line) = opening.line {
            made["f"] = json!(line.id);
        }
        if let Some(heights) = heights {
            made["heights"] = heights;
        }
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
        if let Some(number) = number {
            made["n"] = json!(number);
        }
        if node.json["now"]["modal"].is_number() {
            let backdrop = self.styled(index, Some(Generated::Backdrop), &computed)?;
            made["bd"] = json!(backdrop.id);
        }
        if matches!(node.tag, "input" | "textarea" | "select") {
            self.live += 1;
        }
        if self.live > live {
            self.drawable(index, &computed)?;
        }
        Ok(made)
    }

    fn own(&self, (index, which): Part, computed: &Computed) -> Own {
        if self.gliding.shut + self.counting.hidden > 0 {
            return Own::default();
        }
        let node = &self.elements.nodes[index];
        let prop = |name: &str| &node.json["props"][name];
        let display = computed.word("display");
        let real = which.is_none();
        let list = real && is_list(node.tag) && display != "contents";
        let item = real && node.tag == "li";
        let back = node.tag == "ol" && *prop("reversed") == true;
        let known = !back || items(&computed.values, "counter-reset").next().is_some();
        let start = list.then(|| prop("start")).and_then(whole);
        Own {
            seen: true,
            list: list.then_some(if back { -1.0 } else { 1.0 }),
            first: start.or(known.then_some(1.0)),
            item: display == "list-item",
            value: item.then(|| prop("value")).and_then(whole),
        }
    }

    fn total(
        &mut self,
        at: Part,
        computed: &Computed,
        total: &mut (f64, f64),
    ) -> Result<bool, AppError> {
        let own = self.own(at, computed);
        let to = items(&computed.values, "counter-set")
            .next_back()
            .or(own.value);
        let by = items(&computed.values, "counter-increment").reduce(|sum, by| sum + by);
        let by = by.map_or(f64::from(u8::from(own.item)), |by| -by);
        total.0 += to.unwrap_or(by);
        total.1 = if by == 0.0 { total.1 } else { by };
        let node = &self.elements.nodes[at.0];
        if to.is_some() || at.1.is_some() || node.tag == "svg" {
            return Ok(to.is_some());
        }
        let shut = node.tag == "details" && node.json["now"]["open"] != true;
        let summary = |child: &&usize| self.elements.nodes[**child].tag == "summary";
        let first = node.children.iter().find(summary);
        let shown = node.children.iter().map(|child| (*child, None));
        let shown = shown.filter(|(child, _)| !shut || Some(child) == first);
        let around = [Generated::Before, Generated::After].map(|which| (at.0, Some(which)));
        for at in once(around[0]).chain(shown).chain(once(around[1])) {
            if at.1.is_some() && !self.generates(at) {
                continue;
            }
            let child = self.computed(at.0, at.1, computed)?;
            if at.1.is_none() {
                self.ahead.insert(at.0, (computed.id, child.clone()));
            }
            let written = at.1.is_none() || child.values.get("content").is_some_and(Json::is_array);
            if !written || child.word("display") == "none" || self.own(at, &child).list.is_some() {
                continue;
            }
            if items(&child.values, "counter-reset").next().is_some() {
                break;
            }
            let held = self.containers.len();
            self.contain(at.0, &child);
            let ended = self.total(at, &child, total)?;
            self.containers.truncate(held);
            if ended {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn generates(&self, (index, which): Part) -> bool {
        let node = &self.elements.nodes[index];
        let ticks = matches!(
            node.json["props"]["type"].as_str(),
            Some("checkbox" | "radio")
        );
        (ticks || !matches!(node.tag, "input" | "textarea" | "img" | "canvas"))
            && !self.matched(index, which).is_empty()
    }

    fn contain(&mut self, index: usize, computed: &Computed) {
        let words = |name: &str| {
            let held = computed.values.get(name).and_then(Json::as_array);
            let held = held.into_iter().flatten().filter_map(Json::as_str);
            held.map(str::to_owned).collect::<Vec<_>>()
        };
        let kinds = words("container-type");
        let whole = kinds.iter().any(|kind| kind == "size");
        let along = kinds.iter().any(|kind| kind == "inline-size");
        let vertical = !matches!(computed.word("writing-mode"), "" | "horizontal-tb");
        let (across, down) = match vertical {
            false => (whole || along, whole),
            true => (whole, whole || along),
        };
        if !across && !down && !self.styles.contained {
            return;
        }
        let id = u32::try_from(index).unwrap_or(u32::MAX);
        let mut usual = self.containers.iter().rev();
        let usual = usual.find(|held| held.sides != (false, false));
        let usual = usual.map_or((self.screen.width, self.screen.height), |held| held.size);
        self.containers.push(Held {
            names: words("container-name"),
            sides: (across, down),
            vertical,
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
        let ahead = generated.is_none().then(|| self.ahead.remove(&index));
        let computed = match ahead.flatten() {
            Some((by, computed)) if by == parent.id => computed,
            _ => self.computed(index, generated, parent)?,
        };
        let costly = computed.costly()
            || self.elements.around.everywhere
                && self.matched(index, generated).iter().any(may_cost);
        self.effects += usize::from(costly);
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
            _ => false,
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
            "{place}: {shown} does not work on <{tag}>, because it is or contains a form field or backdrop-filter; put it on an element without them, for example a decoration behind"
        )))
    }

    fn generated(
        &mut self,
        index: usize,
        which: Generated,
        name: &str,
        parent: &Computed,
    ) -> Result<Option<Json>, AppError> {
        let at = (index, Some(which));
        if !self.generates(at) {
            return Ok(None);
        }
        let line = std::mem::take(&mut self.opening).line;
        let computed = self.styled(index, Some(which), parent)?;
        self.watch(at, &computed);
        let written = computed.values.get("content").is_some_and(Json::is_array);
        if !written || computed.word("display") == "none" || self.counting.hidden > 0 {
            return Ok(None);
        }
        let own = self.own(at, &computed);
        let number = self.counting.count(&computed.values, &own);
        let text = self.words(index, &computed)?;
        self.counting.leave();
        let Some(text) = text else {
            return Ok(None);
        };
        let children = match which {
            _ if text.is_empty() => Vec::new(),
            Generated::Before | Generated::After if !out_of_flow(&computed) => {
                self.lettered(&json!(text), &computed)?
            }
            _ => vec![json!(text)],
        };
        let mut made = json!({"type": name, "s": computed.id, "props": {}});
        made["children"] = Json::Array(children);
        if let Some(number) = number {
            made["n"] = json!(number);
        }
        if let Some(line) = line.filter(|_| matches!(computed.word("display"), "" | "inline")) {
            made["f"] = json!(self.computed(index, Some(which), &line)?.id);
        }
        Ok(Some(made))
    }

    fn words(&mut self, index: usize, computed: &Computed) -> Result<Option<String>, AppError> {
        let spoken = || closest(At(self.elements, index), "lang");
        let text = self.counting.words(&computed.values, &spoken);
        self.weigh(text.as_ref().map_or(0, String::len))?;
        Ok(text)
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
            open: &self.open,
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

fn is_list(tag: &str) -> bool {
    matches!(tag, "ol" | "ul" | "menu")
}

fn whole(value: &Json) -> Option<f64> {
    let number = match value {
        Json::String(text) => text.trim().parse().ok(),
        value => value.as_f64(),
    };
    number.map(f64::trunc)
}

fn may_cost(held: &Match) -> bool {
    let named = [
        "filter",
        "backdrop-filter",
        "mix-blend-mode",
        "mask",
        "mask-image",
    ];
    let name = &held.declaration.name;
    let name = name.strip_prefix("-webkit-").unwrap_or(name);
    let usual = ["none", "normal"].contains(&&*print(&held.declaration.value));
    named.contains(&name) && !usual
}

fn descends(name: &str) -> bool {
    name.starts_with("--")
        || name == "zoom"
        || longhands(name).is_some_and(|names| names.iter().any(|name| is_inherited(name)))
}
