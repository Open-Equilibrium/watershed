use super::cascade::Pass;
use super::colour::{self, Rgba};
use super::controls::{is_decor, settle};
use super::elements::At;
use super::faces::{Face, Faces, Wish};
use super::letter;
use super::opening;
use super::property::{
    INHERITED, Props, declare, is_flow, is_inline_flow, is_invalid, is_shorthand, longhands,
    mirrored, standing,
};
use super::selector::{Element, Generated};
use super::sheet::{Declaration, aligns_heading, is_wide, skipped, step_ease};
use super::shown::shown;
use super::styles::{Match, Origin, ordered, settled};
use super::svg::{ELEMENTS, camel};
use super::tokens::{Scanner, Token, cost, print, trimmed};
use super::value::Context;
use super::variables::{Expansion, Facts, Variables, is_personal, uses_variable};
use crate::error::{limit, run};
use crate::{AppError, MAX_CSS_NOTES, MAX_CSS_TINTS, MAX_WORKER_RESPONSE_BYTES};
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

const ATTRIBUTES: &[&str] = &[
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
    "marker-start",
    "marker-mid",
    "marker-end",
    "stroke-miterlimit",
    "clip-rule",
    "vector-effect",
    "dominant-baseline",
    "letter-spacing",
    "paint-order",
    "shape-rendering",
    "flood-color",
    "flood-opacity",
    "filter",
    "clip-path",
    "mask",
];
const MOVING: &[(&str, &[&str])] = &[
    ("rect", &["x", "y", "width", "height", "rx", "ry"]),
    ("circle", &["cx", "cy", "r"]),
    ("ellipse", &["cx", "cy", "rx", "ry"]),
    ("path", &["d"]),
    ("use", &["x", "y"]),
    ("svg", &["x", "y"]),
];
const ZOOMED: [&str; 12] = [
    "font-size",
    "line-height",
    "letter-spacing",
    "word-spacing",
    "text-indent",
    "text-shadow",
    "border-spacing",
    "stroke-width",
    "stroke-dasharray",
    "stroke-dashoffset",
    "text-underline-offset",
    "-webkit-text-stroke-width",
];
const BLACK: Rgba = [0.0, 0.0, 0.0, 1.0];

type Values = BTreeMap<&'static str, Json>;

pub struct Computed {
    pub values: Values,
    pub variables: Rc<Variables>,
    pub size: f64,
    pub line: f64,
    pub face: Face,
    pub own_faces: Option<Json>,
    pub colour: Rgba,
    pub decorated: bool,
    pub dark: bool,
    pub zoom: f64,
    pub id: usize,
}

const UNMOVED: [&str; 4] = [
    "direction",
    "writing-mode",
    "text-orientation",
    "will-change",
];
const EFFECTS: [&str; 4] = ["filter", "backdrop-filter", "mix-blend-mode", "mask-image"];

fn is_effect(name: &str, value: &Json) -> bool {
    match name {
        "filter" | "backdrop-filter" => value.as_array().is_some_and(|list| !list.is_empty()),
        "mix-blend-mode" => value != "normal",
        "mask-image" => value.as_array().is_some_and(|list| !list.is_empty()),
        _ => false,
    }
}

fn tints(name: &str, value: &Json) -> bool {
    let list = value.as_array().filter(|_| name == "filter");
    list.is_some_and(|list| {
        list.len() <= MAX_CSS_TINTS
            && list.iter().all(|part| {
                !matches!(
                    part[0].as_str(),
                    Some("blur" | "drop-shadow" | "url") | None
                )
            })
    })
}

impl Computed {
    pub fn base(variables: Variables, scale: f64) -> Self {
        Self {
            values: Values::new(),
            variables: Rc::new(variables),
            size: 16.0 * scale,
            line: 18.0 * scale,
            face: Face::default(),
            own_faces: None,
            colour: BLACK,
            decorated: false,
            dark: false,
            zoom: scale,
            id: usize::MAX,
        }
    }

    fn dress(
        &mut self,
        values: &Values,
        context: &mut Context,
        (faces, ranks): (&Faces, &[Option<u32>]),
    ) {
        let number = |name: &str| values.get(name).and_then(Json::as_f64);
        let colour = values.get("color").and_then(Json::as_str);
        let colour = colour.and_then(|text| colour::from_hex(text.trim_start_matches('#')));
        self.size = number("font-size").unwrap_or(16.0 * context.zoom);
        self.colour = colour.unwrap_or(BLACK);
        let wish = Wish::of(|name| values.get(name));
        (self.face, self.own_faces) = faces.find(values.get("font-family"), wish, ranks);
        self.face = self.face.sized(wish, self.size / self.zoom);
        context.colour = self.colour;
        context.own = self.face.metrics(self.size, context.own.line);
    }

    pub fn blends(&self) -> bool {
        self.has_effect("mix-blend-mode")
    }

    pub fn masks(&self) -> bool {
        self.has_effect("mask-image")
    }

    pub fn word(&self, name: &str) -> &str {
        self.values.get(name).and_then(Json::as_str).unwrap_or("")
    }

    pub fn refers(&self, name: &str) -> bool {
        let value = self.values.get(name).and_then(Json::as_array);
        let named = |part: &Json| part == "url" || part[0] == "url";
        value.is_some_and(|parts| parts.iter().any(named))
    }

    pub fn has_effect(&self, name: &str) -> bool {
        let value = self.values.get(name);
        value.is_some_and(|value| is_effect(name, value))
    }

    pub fn costly(&self) -> bool {
        let steps = self.values.get("animation-frames").and_then(Json::as_array);
        let steps = steps.into_iter().flatten().filter_map(Json::as_array);
        let costs = |name: &str, value: &Json| is_effect(name, value) && !tints(name, value);
        EFFECTS.iter().any(|name| {
            self.values
                .get(name)
                .is_some_and(|value| costs(name, value))
        }) || steps.flatten().any(|step| {
            let values = step[1].as_object();
            values.is_some_and(|held| held.iter().any(|(name, value)| costs(name, value)))
        })
    }
}

fn put_back(held: &Declaration, stage: Stage, values: &mut Values, before: &Values) {
    let names = longhands(&held.name).unwrap_or_default().into_iter();
    for name in names.filter(|name| stage.sets(name)) {
        match before.get(name) {
            Some(value) => values.insert(name, value.clone()),
            None => values.remove(name),
        };
    }
}

fn placed(held: Option<&Json>, axis: &Json, all: &Json) -> Json {
    let given = all.as_array().map_or(&[][..], Vec::as_slice);
    let held = held.and_then(Json::as_array).map_or(&[][..], Vec::as_slice);
    let at = usize::from(*axis == 1);
    let count = given.len().max(held.len());
    let pair = |index: usize| {
        let usual = json!([0, 0]);
        let mut pair = match held.len() {
            0 => usual,
            count => held[index % count].clone(),
        };
        pair[at] = given[index % given.len().max(1)].clone();
        pair
    };
    json!((0..count).map(pair).collect::<Vec<_>>())
}

fn is_word(value: &[Token], wanted: &str) -> bool {
    matches!(value, [Token::Ident(word)] if word == wanted)
}

fn attribute_length(value: &Json) -> Option<String> {
    let text = match value {
        Json::Number(number) => number.to_string(),
        Json::String(text) => text.trim().to_owned(),
        _ => return None,
    };
    let split = text.find(|char: char| !matches!(char, '0'..='9' | '.'));
    let (number, unit) = text.split_at(split.unwrap_or(text.len()));
    let number: f64 = number.parse().ok()?;
    match unit {
        "" | "px" => Some(format!("{number}px")),
        "%" | "em" | "rem" => Some(format!("{number}{unit}")),
        _ => None,
    }
}

fn rescale(value: &mut Json, by: f64) {
    match value {
        Json::Number(number) => *value = json!(number.as_f64().unwrap_or(0.0) * by),
        Json::Array(parts) => parts.iter_mut().for_each(|part| rescale(part, by)),
        Json::Object(parts) => parts.values_mut().for_each(|part| rescale(part, by)),
        _ => {}
    }
}

fn is_fixed(values: &Values) -> bool {
    let families = values.get("font-family").and_then(Json::as_array);
    families.is_some_and(|families| families.len() == 1 && families[0] == "monospace")
}

fn zoomed(name: &str, value: &mut Json, by: f64) {
    let ratio = name == "line-height" && value.is_number();
    if ZOOMED.contains(&name) && !ratio {
        rescale(value, by);
    }
}

fn fixed(values: &mut Values, parent: &Computed, zoom: f64) {
    const SHARE: f64 = 13.0 / 16.0;
    let (own, before) = (is_fixed(values), is_fixed(&parent.values));
    let kind = values.get("font-size-kind").cloned().unwrap_or(json!(16));
    let size = values
        .get("font-size")
        .and_then(Json::as_f64)
        .unwrap_or(16.0 * zoom);
    let size = match kind.as_f64() {
        Some(_) if own == before && values.contains_key("font-size") => return,
        Some(usual) if own => (usual * SHARE).round().max(9.0) * zoom,
        Some(usual) => usual * zoom,
        None if kind == "set" || own == before => return,
        None if own => size * SHARE,
        None => size / SHARE,
    };
    values.insert("font-size", json!(size));
}

fn line_height(value: Option<&Json>, size: f64, face: Face) -> f64 {
    let px = value.and_then(|value| value["px"].as_f64());
    let times = value.and_then(Json::as_f64).map(|times| times * size);
    px.or(times).unwrap_or_else(|| face.line(size))
}

fn decorated(declared: &[&Match]) -> bool {
    let mut chosen = BTreeSet::new();
    for held in declared.iter().filter(|held| held.origin != Origin::Agent) {
        let names = longhands(&held.declaration.name).unwrap_or_default();
        for name in names.into_iter().filter(|name| is_decor(name)) {
            match is_wide(&held.declaration.value) {
                Some("revert") => chosen.remove(name),
                _ => chosen.insert(name),
            };
        }
    }
    !chosen.is_empty()
}

fn upright(values: &Values) -> bool {
    let mode = values.get("writing-mode");
    mode.is_some_and(|mode| mode != "horizontal-tb")
}

struct Base<'a> {
    parent: &'a Computed,
    usual: &'a Values,
    variables: &'a Variables,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Scheme,
    Font,
    Line,
    Rest,
}

impl Stage {
    fn sets(self, name: &str) -> bool {
        let stage = match name {
            "color-scheme" | "zoom" | "direction" | "writing-mode" => Self::Scheme,
            "font-size"
            | "font-size-kind"
            | "font-family"
            | "font-weight"
            | "font-style"
            | "font-stretch"
            | "font-synthesis-weight"
            | "font-synthesis-style"
            | "color" => Self::Font,
            "line-height" => Self::Line,
            _ => Self::Rest,
        };
        self == stage
    }

    fn touches(self, name: &str) -> bool {
        matches!(name, "font" | "font-synthesis" | "all") || self.sets(name)
    }
}

const ENTRY: usize = 4;
const VARIABLE: usize = 20;

pub type MemoKey = (usize, Vec<u32>, String, String);

impl Pass<'_, '_> {
    pub fn computed(
        &mut self,
        index: usize,
        generated: Option<Generated>,
        parent: &Computed,
    ) -> Result<Rc<Computed>, AppError> {
        let mut matched = self.matched(index, generated);
        if generated == Some(Generated::FirstLetter) {
            matched.retain(|held| letter::takes(&held.declaration.name));
        }
        if generated == Some(Generated::FirstLine) {
            let kept: Result<Vec<_>, _> = matched.iter().map(opening::takes).collect();
            let mut kept = kept.map_err(run)?.into_iter();
            matched.retain(|_| kept.next() == Some(true));
        }
        let mut text = String::new();
        if generated.is_none() {
            let (mut attributes, inline) = self.written(index);
            let moved = |held: &Match| held.declaration.name.starts_with("transition");
            if inline.contains("transition") || matched.iter().any(moved) {
                attributes += &self.placed(index);
            }
            for (origin, written) in [(Origin::Attribute, attributes), (Origin::Inline, inline)] {
                let declarations = self.inline(&written, index)?;
                matched.extend(declarations.iter().map(|declaration| Match {
                    important: false,
                    origin,
                    layer: u32::MAX,
                    specificity: 0,
                    declaration: declaration.clone(),
                }));
                text.push_str(&written);
                text.push('|');
            }
            text.push_str(self.spoken(index));
            ordered(&mut matched);
        }
        let personal = |held: &Match| is_personal(&held.declaration.value);
        if self.styles.personal || matched.iter().any(personal) {
            let at = At(self.elements, index);
            text += &format!(
                "{} {} {}",
                at.place(false, false),
                at.place(true, false),
                at.written()
            );
        }
        if !self.containers.is_empty() {
            text += &format!("|{:?}", self.container());
        }
        if let Some(mark) = self.gliding.mark((index, generated)) {
            text += &mark;
        }
        self.at = index;
        self.part = generated;
        self.elements.work.spend(matched.len() + text.len() / 16);
        self.elements.work.check()?;
        let ids = matched.iter().map(|held| held.declaration.id).collect();
        let key = (
            parent.id,
            ids,
            text,
            self.elements.nodes[index].tag.to_owned(),
        );
        if let Some(known) = self.memo.get(&key) {
            return Ok(known.clone());
        }
        let mut computed = self.compute(&matched, parent)?;
        let node = &self.elements.nodes[index];
        let kind = node.json["props"]["type"].as_str().unwrap_or("");
        let (decorated, dark) = (computed.decorated, computed.dark);
        settle(node.tag, kind, &mut computed.values, decorated, dark);
        let spoken = self.spoken(index);
        if generated.is_none() && !spoken.is_empty() {
            computed.values.insert("font-locale", json!(spoken));
        }
        computed.id = self.table.len();
        let values = shown(&computed.values, computed.zoom);
        self.weigh(values.to_string().len())?;
        self.table.push(values);
        let computed = Rc::new(computed);
        self.memo.insert(key, computed.clone());
        Ok(computed)
    }

    pub fn weigh(&mut self, bytes: usize) -> Result<(), AppError> {
        self.bytes += bytes;
        match self.bytes > MAX_WORKER_RESPONSE_BYTES {
            true => Err(limit(format!(
                "the styles of the App view are over {MAX_WORKER_RESPONSE_BYTES} bytes"
            ))),
            false => Ok(()),
        }
    }

    fn spoken(&self, index: usize) -> &str {
        let lang = self.elements.nodes[index].json["props"]["lang"].as_str();
        lang.filter(|lang| lang.len() <= 35).unwrap_or("")
    }

    fn placed(&self, index: usize) -> String {
        let node = &self.elements.nodes[index];
        let names = MOVING.iter().find(|(tag, _)| *tag == node.tag);
        let names = names.map_or(&[][..], |(_, names)| names);
        let given = names.iter().filter_map(|name| {
            let value = &node.json["props"][*name];
            let length = match *name {
                "d" => {
                    let path = value
                        .as_str()
                        .filter(|path| !path.contains(['"', '\\', '\n']));
                    path.map(|path| format!("path(\"{path}\")"))
                }
                "x" | "y" | "cx" | "cy" => {
                    let back = value
                        .as_str()
                        .is_some_and(|text| text.trim().starts_with('-'));
                    let back = back || value.as_f64().is_some_and(|number| number < 0.0);
                    let length = match value {
                        Json::String(text) => json!(text.trim().trim_start_matches('-')),
                        value => json!(value.as_f64()?.abs()),
                    };
                    let sign = if back { "-" } else { "" };
                    attribute_length(&length).map(|length| format!("{sign}{length}"))
                }
                _ => attribute_length(value),
            };
            length.map(|length| format!("{name}:{length};"))
        });
        given.collect()
    }

    fn written(&self, index: usize) -> (String, String) {
        let props = &self.elements.nodes[index].json["props"];
        let mut attributes = String::new();
        for name in ATTRIBUTES {
            let value = match &props[camel(name).as_str()] {
                Json::String(value) => value.trim().to_owned(),
                Json::Number(value) => value.to_string(),
                _ => continue,
            };
            let plain = matches!(*name, "font-size" | "letter-spacing");
            let unit = if plain && value.parse::<f64>().is_ok() {
                "px"
            } else {
                ""
            };
            attributes += &format!("{name}:{value}{unit};");
        }
        if matches!(self.elements.nodes[index].tag, "svg" | "img") {
            for name in ["width", "height"] {
                if let Some(length) = attribute_length(&props[name]) {
                    attributes += &format!("{name}:{length};");
                }
            }
        }
        let inline = props["style"].as_object().into_iter().flatten();
        let inline = inline
            .map(|(name, value)| format!("{name}:{};", value.as_str().unwrap_or_default()))
            .collect();
        (attributes, inline)
    }

    fn inline(&mut self, text: &str, index: usize) -> Result<Rc<Vec<Rc<Declaration>>>, AppError> {
        if let Some(held) = self.inline.get(text) {
            return Ok(held.clone());
        }
        let place = format!("the style of <{}>", self.elements.nodes[index].tag);
        let mut made = Vec::new();
        let mut scanner = Scanner::new(text);
        let mut until = |stops: &[char], wanted: char| {
            let tokens = scanner.until(stops);
            let tokens = tokens.map_err(|error| run(format!("{place}: {}", error.message)))?;
            Ok::<_, AppError>((tokens, scanner.eat(wanted)))
        };
        loop {
            let (name, named) = until(&[':', ';'], ':')?;
            if !named {
                break;
            }
            let (value, _) = until(&[';'], ';')?;
            made.push(Rc::new(Declaration {
                cost: cost(&value),
                id: u32::MAX,
                name: print(&name),
                value: trimmed(&value).to_vec(),
                important: false,
                folder: String::new(),
                place: place.clone(),
            }));
        }
        let made = Rc::new(made);
        self.inline.insert(text.to_owned(), made.clone());
        Ok(made)
    }

    fn spend(&self, steps: usize, held: Option<&Declaration>) -> Result<(), AppError> {
        self.elements.work.spend(steps);
        if let Some(held) = held {
            self.elements.work.blame(|| held.place.clone());
        }
        self.elements.work.check()
    }

    fn variables(
        &mut self,
        matched: &[Match],
        parent: &Computed,
        context: &Context,
    ) -> Result<Rc<Variables>, AppError> {
        let declared = matched
            .iter()
            .filter(|held| held.declaration.name.starts_with("--"));
        let set = settled(declared);
        let resets = self.open.registered.iter().any(|(name, known)| {
            let missing = || !parent.variables.contains_key(*name);
            !known.inherits || known.initial.is_some() && missing()
        });
        let glides = self.gliding.given.get(&(self.at, self.part)).cloned();
        if set.is_empty() && !resets && glides.is_none() {
            return Ok(parent.variables.clone());
        }
        let first = set.values().next().map(|held| &***held);
        self.spend(
            VARIABLE * (parent.variables.len() + set.len() + self.open.registered.len()),
            first,
        )?;
        let mut raw = (*parent.variables).clone();
        for (name, known) in &self.open.registered {
            if let Some(initial) = &known.initial
                && (!known.inherits || !raw.contains_key(*name))
            {
                raw.insert((*name).into(), initial.clone());
            }
        }
        for (name, held) in &set {
            self.spend(held.cost, Some(held))?;
            raw.insert((*name).into(), Rc::new(held.value.clone()));
        }
        let glides = glides.unwrap_or_default();
        raw.extend(glides.iter().cloned());
        let mut own = raw.clone();
        let mut unknowns = Vec::new();
        for (name, held) in set {
            if glides.iter().any(|(glided, _)| **glided == *name) {
                continue;
            }
            let registered = self.open.registered.get(name);
            let wide =
                is_wide(&held.value).filter(|word| *word != "initial" || registered.is_some());
            if let Some(word) = wide {
                let inherits = registered.is_none_or(|known| known.inherits);
                let kept = word == "inherit" || (word != "initial" && inherits);
                let initial = registered.and_then(|known| known.initial.clone());
                let found = match kept {
                    true => parent.variables.get(name).cloned(),
                    false => initial,
                };
                match found {
                    Some(found) => own.insert(name.into(), found),
                    None => own.remove(name),
                };
                continue;
            }
            let (value, steps, unknown) = self.expanded(&raw, Some(name), &held.value);
            self.spend(steps, Some(held))?;
            let value =
                value.map_err(|message| run(format!("{}: {name}: {message}", held.place)))?;
            if let Some(unknown) = unknown {
                unknowns.push(format!("{}: {name}: {unknown}", held.place));
            }
            let initial = held.value.len() == 1 && is_word(&held.value, "initial");
            let Some(mut value) = value.filter(|_| !initial) else {
                own.remove(name);
                continue;
            };
            if let Some(known) = registered {
                let fits = known.computed(&value, context);
                let above = parent.variables.get(name).filter(|_| known.inherits);
                match (fits, above.or(known.initial.as_ref())) {
                    (Some(found), _) => value = found,
                    (None, Some(usual)) => value.clone_from(usual),
                    (None, None) => continue,
                }
            }
            own.insert(name.into(), Rc::new(value));
        }
        unknowns.into_iter().for_each(|note| self.note(note));
        Ok(Rc::new(own))
    }

    fn container(&self) -> (f64, f64) {
        let around = self.containers.iter().rev();
        let across = around.clone().find(|held| held.sides.0);
        let down = around.clone().find(|held| held.sides.1);
        (
            across.map_or(self.screen.width, |held| held.size.0),
            down.map_or(self.screen.height, |held| held.size.1),
        )
    }

    fn expanded(
        &self,
        variables: &Variables,
        within: Option<&str>,
        value: &[Token],
    ) -> (Result<Option<Vec<Token>>, String>, usize, Option<String>) {
        let at = At(self.elements, self.at);
        let ahead = at.place(false, false);
        let facts = Facts {
            attribute: &|name| at.attribute(name),
            place: ahead,
            count: ahead + at.place(true, false) - 1,
            screen: self.screen,
            open: &self.open,
        };
        let mut expansion = Expansion::new(variables, within, facts);
        let value = expansion.whole(value);
        (value, expansion.steps(), expansion.unknown())
    }

    fn compute(&mut self, matched: &[Match], parent: &Computed) -> Result<Computed, AppError> {
        let declared = matched.iter();
        let declared: Vec<_> = declared
            .filter(|held| !held.declaration.name.starts_with("--"))
            .collect();
        let metrics = parent.face.metrics(parent.size, parent.line);
        let mut context = Context {
            own: metrics,
            parent: metrics,
            root: self.root,
            width: self.screen.width,
            height: self.screen.height,
            container: self.container(),
            stands: upright(&parent.values),
            dark: self.screen.dark,
            colour: parent.colour,
            zoom: 1.0,
            scale: self.screen.scale,
            weight: parent
                .values
                .get("font-weight")
                .and_then(Json::as_f64)
                .unwrap_or(400.0),
            sized: parent
                .values
                .get("font-size-kind")
                .is_some_and(|kind| kind == "set"),
            folder: String::new(),
        };
        let variables = self.variables(matched, parent, &context)?;
        let inherited = parent.values.iter();
        let mut values: Values = inherited
            .filter(|(name, _)| INHERITED.contains(name))
            .map(|(name, value)| (*name, value.clone()))
            .collect();
        let usual = self.usual(matched, parent)?;
        let base = Base {
            parent,
            usual: &usual,
            variables: &variables,
        };
        self.set_up(&declared, &mut values, &base, &mut context)?;
        let mut made = Computed {
            values: Values::new(),
            variables: variables.clone(),
            size: parent.size,
            line: parent.line,
            face: parent.face,
            own_faces: None,
            colour: parent.colour,
            decorated: false,
            dark: context.dark,
            zoom: context.zoom,
            id: 0,
        };
        let layered = |held: &&Match| is_wide(&held.declaration.value) == Some("revert-layer");
        let layered = declared.iter().any(layered);
        for stage in [Stage::Font, Stage::Line, Stage::Rest] {
            let (mut group, mut before) = (None, Values::new());
            for held in &declared {
                if layered && group != Some((held.important, held.origin, held.layer)) {
                    group = Some((held.important, held.origin, held.layer));
                    self.spend(values.len(), Some(&held.declaration))?;
                    before.clone_from(&values);
                }
                let held = &*held.declaration;
                if !stage.touches(&held.name) {
                    continue;
                }
                match is_wide(&held.value) {
                    Some("revert-layer") => put_back(held, stage, &mut values, &before),
                    _ => self.apply(held, stage, &mut values, &base, &mut context)?,
                }
            }
            match stage {
                Stage::Scheme => {}
                Stage::Font => {
                    fixed(&mut values, parent, context.zoom);
                    let faces = (&self.styles.faces, &self.open.fonts[..]);
                    made.dress(&values, &mut context, faces);
                }
                Stage::Line => {
                    made.line = line_height(values.get("line-height"), made.size, made.face);
                    context.own.line = made.line;
                    if parent.id == usize::MAX {
                        context.root = made
                            .face
                            .metrics(made.size / made.zoom, made.line / made.zoom);
                    }
                }
                Stage::Rest => {}
            }
        }
        values.retain(|name, value| !name.starts_with("border-image-") || *value != json!([]));
        self.animate(&mut values, matched, &variables, &context)?;
        if let Some(thick) = values.get_mut("text-decoration-thickness")
            && *thick == "from-font"
        {
            *thick = json!(made.face.underline * made.size);
        }
        if self.elements.nodes[self.at].tag == "text" {
            values.insert("x-height", json!(context.own.ex));
        }
        if let Some(faces) = made.own_faces.take() {
            values.insert("font-faces", faces);
        }
        let inline = values.get("display").is_none_or(|kind| kind == "inline");
        if inline && upright(&values) != upright(&parent.values) {
            values.insert("display", json!("inline-block"));
        }
        made.values = values;
        made.decorated = decorated(&declared);
        Ok(made)
    }

    fn set_up(
        &mut self,
        declared: &[&Match],
        values: &mut Values,
        base: &Base<'_>,
        context: &mut Context,
    ) -> Result<(), AppError> {
        for held in declared.iter().map(|held| &*held.declaration) {
            if Stage::Scheme.touches(&held.name) {
                self.apply(held, Stage::Scheme, values, base, context)?;
            }
        }
        let schemes = values
            .get("color-scheme")
            .and_then(Json::as_str)
            .unwrap_or("");
        let offers = |scheme: &str| schemes.split(' ').any(|word| word == scheme);
        context.dark = offers("dark") && (self.screen.dark || !offers("light"));
        let tag = self.elements.nodes[self.at].tag;
        let inner = !self.copying.is_empty() || self.elements.within_drawing(self.at);
        let shape = ELEMENTS.contains(&tag) && (tag != "svg" || inner);
        context.stands = upright(values);
        let own = values.get("zoom").and_then(Json::as_f64).unwrap_or(1.0);
        context.zoom = match shape {
            true => 1.0,
            false => (base.parent.zoom * own).clamp(0.01, 100.0),
        };
        let by = context.zoom / base.parent.zoom;
        if by != 1.0 {
            for (name, value) in values.iter_mut() {
                zoomed(name, value, by);
            }
            let parent = base.parent;
            context.parent = parent.face.metrics(parent.size * by, parent.line * by);
            context.own = context.parent;
        }
        Ok(())
    }

    fn usual(&mut self, matched: &[Match], parent: &Computed) -> Result<Values, AppError> {
        let own = |held: &&Match| held.origin != Origin::Agent;
        let reverts = |held: &Match| is_wide(&held.declaration.value) == Some("revert");
        if !matched.iter().filter(own).any(reverts) {
            return Ok(Values::new());
        }
        let agent = matched.iter().filter(|held| held.origin == Origin::Agent);
        let agent: Vec<Match> = agent.cloned().collect();
        Ok(self.compute(&agent, parent)?.values)
    }

    fn apply(
        &mut self,
        held: &Declaration,
        stage: Stage,
        values: &mut Values,
        base: &Base<'_>,
        context: &mut Context,
    ) -> Result<(), AppError> {
        if aligns_heading(&held.value) {
            let align = match base.parent.values.get("text-align") {
                Some(align) if align != "start" => align.clone(),
                _ => json!("center"),
            };
            values.insert("text-align", align);
            return Ok(());
        }
        let flips = is_inline_flow(&held.name)
            && values
                .get("direction")
                .is_some_and(|direction| direction == "rtl");
        let stands = is_flow(&held.name) && upright(values);
        let turned = |name: &'static str| {
            let along = flips.then(|| mirrored(name)).flatten().unwrap_or(name);
            stands.then(|| standing(along)).flatten().unwrap_or(along)
        };
        let names = longhands(&held.name)
            .unwrap_or_default()
            .into_iter()
            .map(turned);
        let names = names.filter(|name| stage.sets(name));
        let Some(word) = is_wide(&held.value) else {
            context.folder.clone_from(&held.folder);
            let Some(props) = self.read(held, base.variables, context)? else {
                names.for_each(|name| {
                    let inherited = base.parent.values.get(name);
                    match inherited.filter(|_| INHERITED.contains(&name)) {
                        Some(value) => values.insert(name, value.clone()),
                        None => values.remove(name),
                    };
                });
                return Ok(());
            };
            if is_shorthand(&held.name) {
                names.for_each(|name| {
                    values.remove(name);
                });
            }
            let props = props.into_iter().map(|(name, value)| (turned(name), value));
            for (name, value) in props.filter(|(name, _)| stage.sets(name)) {
                let value = match value.get("axis") {
                    Some(axis) => placed(values.get(name), axis, &value["all"]),
                    None if matches!(name, "float" | "clear") => physical(value, base.parent),
                    None => value,
                };
                values.insert(name, value);
            }
            return Ok(());
        };
        let by = context.zoom / base.parent.zoom;
        for name in names {
            let inherits = word == "inherit" || (word == "unset" && INHERITED.contains(&name));
            let found = match word {
                "revert" => base.usual.get(name),
                _ => base.parent.values.get(name).filter(|_| inherits),
            };
            match found {
                Some(value) => {
                    let mut value = value.clone();
                    if by != 1.0 && word != "revert" {
                        zoomed(name, &mut value, by);
                    }
                    values.insert(name, value)
                }
                None => values.remove(name),
            };
        }
        Ok(())
    }

    fn read(
        &mut self,
        held: &Declaration,
        variables: &Variables,
        context: &Context,
    ) -> Result<Option<Props>, AppError> {
        self.spend(ENTRY + held.cost, Some(held))?;
        let mut props = Props::new();
        let outcome = if uses_variable(&held.value) {
            let (value, steps, unknown) = self.expanded(variables, None, &held.value);
            self.spend(steps, Some(held))?;
            if let Some(unknown) = unknown {
                self.note(format!("{}: {}: {unknown}", held.place, held.name));
            }
            let value = value.map_err(|message| format!("{}: {message}", held.name));
            match value {
                Ok(None) => return Ok(None),
                Ok(Some(value)) => match declare(&held.name, &value, context, &mut props) {
                    Err(message) if is_invalid(&held.name, &value) => {
                        self.note(format!("{}: {}", held.place, skipped(&message)));
                        return Ok(None);
                    }
                    outcome => outcome,
                },
                Err(message) => Err(message),
            }
        } else {
            declare(&held.name, &held.value, context, &mut props)
        };
        outcome.map_err(|message| run(format!("{}: {message}", held.place)))?;
        Ok(Some(props))
    }

    fn note(&mut self, note: String) {
        if self.notes.len() < MAX_CSS_NOTES && !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }

    fn animate(
        &mut self,
        values: &mut Values,
        matched: &[Match],
        variables: &Variables,
        context: &Context,
    ) -> Result<(), AppError> {
        let names = values.get("animation-name").and_then(Json::as_array);
        let names = names.cloned().unwrap_or_default();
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
            let Some(found) = self.open.keyframes(name) else {
                let user = matched.iter().rev().map(|held| &held.declaration);
                let user = user
                    .into_iter()
                    .find(|held| held.name.starts_with("animation"));
                let place = user.map_or("the style", |held| held.place.as_str());
                return Err(run(format!("{place}: no @keyframes rule is named {name}")));
            };
            let Some(found) = found else {
                all.push(json!([]));
                continue;
            };
            let mut steps = Vec::new();
            for (offset, declarations) in &found.steps {
                let mut step = Map::new();
                for held in declarations.iter() {
                    let (name, place) = (&held.name, &held.place);
                    if name.starts_with("--") {
                        return Err(run(format!(
                            "{place}: @keyframes cannot change {name}; change the property that uses it, for example rotate"
                        )));
                    }
                    let instead = match &**name {
                        "zoom" => "scale",
                        "color-scheme" => "color and background",
                        _ => "",
                    };
                    if !instead.is_empty() {
                        return Err(run(format!(
                            "{place}: @keyframes cannot change {name}; change {instead}"
                        )));
                    }
                    if name.starts_with("animation-") || UNMOVED.contains(&&**name) {
                        continue;
                    }
                    let inner = Context {
                        folder: held.folder.clone(),
                        ..context.clone()
                    };
                    let read = self.read(held, variables, &inner)?.into_iter().flatten();
                    step.extend(read.map(|(name, value)| (name.to_owned(), value)));
                }
                steps.push(json!([offset, step, step_ease(declarations)]));
            }
            all.push(json!(steps));
        }
        values.insert("animation-frames", json!(all));
        Ok(())
    }
}

fn physical(side: Json, parent: &Computed) -> Json {
    let back = parent
        .values
        .get("direction")
        .is_some_and(|way| way == "rtl");
    match (side.as_str(), back) {
        (Some("inline-start"), false) | (Some("inline-end"), true) => json!("left"),
        (Some("inline-start" | "inline-end"), _) => json!("right"),
        _ => side,
    }
}
