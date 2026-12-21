use super::cascade::Pass;
use super::colour::{self, Rgba};
use super::controls::{is_decor, settle};
use super::faces::{Face, Faces};
use super::property::{INHERITED, Props, declare, is_shorthand, longhands};
use super::selector::Generated;
use super::sheet::{Declaration, aligns_heading, is_wide, step_ease};
use super::styles::{Match, Origin, ordered};
use super::svg::camel;
use super::tokens::{Scanner, print, trimmed};
use super::value::Context;
use super::variables::{Expansion, Variables, uses_variable};
use crate::error::{limit, run};
use crate::{AppError, MAX_CSS_EXPANSION, MAX_WORKER_RESPONSE_BYTES};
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
    "flood-color",
    "flood-opacity",
    "filter",
];
const BLACK: Rgba = [0.0, 0.0, 0.0, 1.0];

type Values = BTreeMap<&'static str, Json>;

pub struct Computed {
    pub values: Values,
    pub variables: Rc<Variables>,
    pub size: f64,
    pub line: f64,
    pub face: Face,
    pub colour: Rgba,
    pub decorated: bool,
    pub id: usize,
}

const EFFECTS: [&str; 4] = ["filter", "backdrop-filter", "mix-blend-mode", "mask-image"];

fn is_effect(name: &str, value: &Json) -> bool {
    match name {
        "filter" | "backdrop-filter" => value.as_array().is_some_and(|list| !list.is_empty()),
        "mix-blend-mode" => value != "normal",
        "mask-image" => value.is_object(),
        _ => false,
    }
}

impl Computed {
    pub fn base(variables: Variables) -> Self {
        Self {
            values: Values::new(),
            variables: Rc::new(variables),
            size: 16.0,
            line: 19.0,
            face: Face::default(),
            colour: BLACK,
            decorated: false,
            id: usize::MAX,
        }
    }

    fn dress(&mut self, values: &Values, context: &mut Context, faces: &Faces) {
        let number = |name: &str| values.get(name).and_then(Json::as_f64);
        let colour = values.get("color").and_then(Json::as_str);
        let colour = colour.and_then(|text| colour::from_hex(text.trim_start_matches('#')));
        self.size = number("font-size").unwrap_or(16.0);
        self.colour = colour.unwrap_or(BLACK);
        let weight = number("font-weight").unwrap_or(400.0);
        self.face = faces.find(values.get("font-family"), weight);
        (context.em, context.colour) = (self.size, self.colour);
        (context.zero, context.ex) = (self.face.zero * self.size, self.face.ex * self.size);
    }

    pub fn blends(&self) -> bool {
        self.has_effect("mix-blend-mode")
    }

    pub fn masks(&self) -> bool {
        self.has_effect("mask-image")
    }

    pub fn has_effect(&self, name: &str) -> bool {
        let value = self.values.get(name);
        value.is_some_and(|value| is_effect(name, value))
    }

    pub fn costly(&self) -> bool {
        let steps = self.values.get("animation-frames").and_then(Json::as_array);
        let steps = steps.into_iter().flatten().filter_map(Json::as_array);
        EFFECTS.iter().any(|name| self.has_effect(name))
            || steps.flatten().any(|step| {
                let values = step[1].as_object();
                values.is_some_and(|held| held.iter().any(|(name, value)| is_effect(name, value)))
            })
    }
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

fn line_height(value: Option<&Json>, size: f64, face: Face) -> f64 {
    let px = value.and_then(|value| value["px"].as_f64());
    let times = value.and_then(Json::as_f64).unwrap_or(face.height);
    px.unwrap_or(times * size)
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

struct Base<'a> {
    parent: &'a Computed,
    usual: &'a Values,
    variables: &'a Variables,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Font,
    Line,
    Rest,
}

impl Stage {
    fn sets(self, name: &str) -> bool {
        let stage = match name {
            "font-size" | "font-family" | "font-weight" | "color" => Self::Font,
            "line-height" => Self::Line,
            _ => Self::Rest,
        };
        self == stage
    }

    fn touches(self, name: &str) -> bool {
        matches!(name, "font" | "all") || self.sets(name)
    }
}

pub type MemoKey = (usize, Vec<u32>, String);

impl Pass<'_, '_> {
    pub fn computed(
        &mut self,
        index: usize,
        generated: Option<Generated>,
        parent: &Computed,
    ) -> Result<Rc<Computed>, AppError> {
        let mut matched = self.matched(index, generated);
        let mut text = String::new();
        if generated.is_none() {
            let (attributes, inline) = self.written(index);
            for (origin, written) in [(Origin::Attribute, attributes), (Origin::Inline, inline)] {
                let declarations = self.inline(&written, index)?;
                matched.extend(declarations.iter().map(|declaration| Match {
                    important: false,
                    origin,
                    specificity: 0,
                    declaration: declaration.clone(),
                }));
                text.push_str(&written);
                text.push('|');
            }
            ordered(&mut matched);
        }
        let ids = matched.iter().map(|held| held.declaration.id).collect();
        let key = (parent.id, ids, text);
        if let Some(known) = self.memo.get(&key) {
            return Ok(known.clone());
        }
        let mut computed = self.compute(&matched, parent)?;
        let node = &self.elements.nodes[index];
        let kind = node.json["props"]["type"].as_str().unwrap_or("");
        let (decorated, dark) = (computed.decorated, self.screen.dark);
        settle(node.tag, kind, &mut computed.values, decorated, dark);
        computed.id = self.table.len();
        let values = json!(computed.values);
        self.bytes += values.to_string().len();
        if self.bytes > MAX_WORKER_RESPONSE_BYTES {
            return Err(limit(format!(
                "the styles of the App view are over {MAX_WORKER_RESPONSE_BYTES} bytes"
            )));
        }
        self.table.push(values);
        let computed = Rc::new(computed);
        self.memo.insert(key, computed.clone());
        Ok(computed)
    }

    fn written(&self, index: usize) -> (String, String) {
        let props = &self.elements.nodes[index].json["props"];
        let mut attributes = String::new();
        for name in ATTRIBUTES {
            match &props[camel(name).as_str()] {
                Json::String(value) if *name == "filter" && value.trim().starts_with("url(") => {}
                Json::String(value) => attributes += &format!("{name}:{value};"),
                Json::Number(value) => attributes += &format!("{name}:{value};"),
                _ => {}
            }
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

    fn spend(&mut self, values: usize) -> Result<(), AppError> {
        self.expanded += values;
        match self.expanded > MAX_CSS_EXPANSION {
            true => Err(limit(format!(
                "the App view's custom properties expand to more than {MAX_CSS_EXPANSION} values"
            ))),
            false => Ok(()),
        }
    }

    fn variables(
        &mut self,
        matched: &[Match],
        parent: &Computed,
    ) -> Result<Rc<Variables>, AppError> {
        let declared = matched.iter().map(|held| &held.declaration);
        let declared = declared.filter(|held| held.name.starts_with("--"));
        let set: BTreeMap<&str, &Rc<Declaration>> =
            declared.map(|held| (held.name.as_str(), held)).collect();
        if set.is_empty() {
            return Ok(parent.variables.clone());
        }
        self.spend(parent.variables.len() + set.len())?;
        let mut raw = (*parent.variables).clone();
        for (name, held) in &set {
            raw.insert((*name).to_owned(), Rc::new(held.value.clone()));
        }
        let mut own = raw.clone();
        for (name, held) in set {
            let mut expansion = Expansion::new(&raw, Some(name));
            let value = expansion.expand(&held.value);
            self.spend(expansion.values)?;
            let value =
                value.map_err(|message| run(format!("{}: {name}: {message}", held.place)))?;
            own.insert(name.to_owned(), Rc::new(value));
        }
        Ok(Rc::new(own))
    }

    fn compute(&mut self, matched: &[Match], parent: &Computed) -> Result<Computed, AppError> {
        let variables = self.variables(matched, parent)?;
        let mut context = Context {
            em: parent.size,
            parent: parent.size,
            parent_ex: parent.face.ex * parent.size,
            rem: self.root_size,
            zero: parent.face.zero * parent.size,
            ex: parent.face.ex * parent.size,
            line: parent.line,
            width: self.screen.width,
            height: self.screen.height,
            dark: self.screen.dark,
            colour: parent.colour,
            folder: String::new(),
        };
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
        let declared = matched.iter();
        let declared: Vec<_> = declared
            .filter(|held| !held.declaration.name.starts_with("--"))
            .collect();
        let mut made = Computed {
            values: Values::new(),
            variables: variables.clone(),
            size: parent.size,
            line: parent.line,
            face: parent.face,
            colour: parent.colour,
            decorated: false,
            id: 0,
        };
        for stage in [Stage::Font, Stage::Line, Stage::Rest] {
            for held in declared.iter().map(|held| &*held.declaration) {
                if stage.touches(&held.name) {
                    self.apply(held, stage, &mut values, &base, &mut context)?;
                }
            }
            match stage {
                Stage::Font => made.dress(&values, &mut context, &self.styles.faces),
                Stage::Line => {
                    made.line = line_height(values.get("line-height"), made.size, made.face);
                    context.line = made.line;
                }
                Stage::Rest => {}
            }
        }
        self.animate(&mut values, matched, &variables, &context)?;
        if let Some(thick) = values.get_mut("text-decoration-thickness")
            && *thick == "from-font"
        {
            *thick = json!(made.face.underline * made.size);
        }
        made.values = values;
        made.decorated = decorated(&declared);
        Ok(made)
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
        let names = longhands(&held.name).unwrap_or_default().into_iter();
        let names = names.filter(|name| stage.sets(name));
        let Some(word) = is_wide(&held.value) else {
            context.folder.clone_from(&held.folder);
            let props = self.read(held, base.variables, context)?.into_iter();
            if is_shorthand(&held.name) {
                names.for_each(|name| {
                    values.remove(name);
                });
            }
            values.extend(props.filter(|(name, _)| stage.sets(name)));
            return Ok(());
        };
        for name in names {
            let inherits = word == "inherit" || (word == "unset" && INHERITED.contains(&name));
            let found = match word {
                "revert" => base.usual.get(name),
                _ => base.parent.values.get(name).filter(|_| inherits),
            };
            match found {
                Some(value) => values.insert(name, value.clone()),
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
    ) -> Result<Props, AppError> {
        let mut props = Props::new();
        let outcome = if uses_variable(&held.value) {
            let mut expansion = Expansion::new(variables, None);
            let value = expansion.expand(&held.value);
            self.spend(expansion.values)?;
            let value = value.map_err(|message| format!("{}: {message}", held.name));
            value.and_then(|value| declare(&held.name, &value, context, &mut props))
        } else {
            declare(&held.name, &held.value, context, &mut props)
        };
        outcome.map_err(|message| run(format!("{}: {message}", held.place)))?;
        Ok(props)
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
        let styles = self.styles;
        let mut all = Vec::new();
        for name in names.iter().filter_map(Json::as_str) {
            if name == "none" {
                all.push(json!([]));
                continue;
            }
            let Some(found) = styles.keyframes(name) else {
                let user = matched.iter().rev().map(|held| &held.declaration);
                let user = user
                    .into_iter()
                    .find(|held| held.name.starts_with("animation"));
                let place = user.map_or("the style", |held| held.place.as_str());
                return Err(run(format!("{place}: no @keyframes rule is named {name}")));
            };
            let mut steps = Vec::new();
            for (offset, declarations) in &found.steps {
                let mut step = Map::new();
                for held in declarations.iter() {
                    if held.name.starts_with("--") || held.name.starts_with("animation-") {
                        continue;
                    }
                    let inner = Context {
                        folder: held.folder.clone(),
                        ..context.clone()
                    };
                    let read = self.read(held, variables, &inner)?.into_iter();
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
