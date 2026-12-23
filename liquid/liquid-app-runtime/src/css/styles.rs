use super::assets;
use super::cascade::Around;
use super::faces::Faces;
use super::font_face::{Descriptors, Source};
use super::media;
use super::registered::Registered;
use super::selector::{Element, Generated, Key, Selector, Selectors};
use super::sheet::{AGENT_PATH, Declaration, Gate, Ids, Keyframes, Rule, Sheet, parse};
use super::variables::is_personal;
use crate::AppError;
use crate::error::build;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

const AGENT: &str = include_str!("agent.css");

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    Agent,
    Attribute,
    App,
    Inline,
}

#[derive(Clone, Debug)]
pub struct Match {
    pub important: bool,
    pub origin: Origin,
    pub layer: u32,
    pub specificity: u32,
    pub declaration: Rc<Declaration>,
}

#[derive(Debug, Default)]
pub struct Styles {
    rules: Vec<(bool, Rule)>,
    keyframes: Vec<Keyframes>,
    pub fonts: Vec<Descriptors>,
    pub urls: Vec<(String, String)>,
    pub notes: Vec<String>,
    pub faces: Faces,
    index: HashMap<Key, Vec<(usize, usize)>>,
    stateful: Vec<(usize, Selectors, bool)>,
    layers: Vec<u32>,
    pub registered: BTreeMap<String, Registered>,
    pub contained: bool,
    pub personal: bool,
}

impl Styles {
    pub fn new(files: &[(&str, &str)]) -> Result<Self, AppError> {
        let mut ids = Ids::default();
        let mut styles = Self::default();
        styles.add(true, parse(AGENT_PATH, AGENT, &mut ids)?);
        for (path, source) in files {
            styles.add(false, parse(path, source, &mut ids)?);
        }
        styles.layers = ids.layers.ranks();
        let gates = styles.rules.iter().flat_map(|(_, rule)| &rule.gates);
        let mut gates = gates.map(|gate| matches!(**gate, Gate::Container(_)));
        styles.contained = gates.any(|contained| contained);
        let steps = styles.keyframes.iter().flat_map(|frames| &frames.steps);
        let mut steps = steps.flat_map(|(_, declarations)| declarations.iter());
        styles.personal = steps.any(|held| is_personal(&held.value));
        for (rule, (_, held)) in styles.rules.iter().enumerate() {
            for (selector, found) in held.selectors.all.iter().enumerate() {
                let places = styles.index.entry(found.key.clone()).or_default();
                places.push((rule, selector));
            }
        }
        let mut seen = HashSet::new();
        for (rule, (_, held)) in styles.rules.iter().enumerate() {
            let mut visit = |group: &Selectors, whole: bool| {
                let new = group.stateful && seen.insert((Rc::as_ptr(group), whole));
                if new {
                    styles.stateful.push((rule, group.clone(), whole));
                }
                new
            };
            if visit(&held.selectors, true) {
                held.selectors.deeper(&mut visit);
            }
        }
        Ok(styles)
    }

    pub fn learn(&mut self, files: &BTreeMap<String, String>) -> Result<(), AppError> {
        for (index, font) in self.fonts.iter_mut().enumerate() {
            for source in std::mem::take(&mut font.sources) {
                match source {
                    Source::Local(family, weight, italic) => {
                        font.local = Some((family, weight, italic));
                    }
                    Source::File(name) => font.file = Some(name),
                }
                let held = font
                    .file
                    .as_ref()
                    .is_none_or(|name| files.contains_key(name));
                if held {
                    break;
                }
            }
            let text =
                match &font.file {
                    Some(name) => Some(files.get(name).ok_or_else(|| {
                        build(format!("{}: the App has no file {name}", font.place))
                    })?),
                    None => None,
                };
            let bytes = text.and_then(|text| assets::decode(text));
            self.faces.learn(index, font.clone(), bytes.as_deref());
        }
        Ok(())
    }

    fn add(&mut self, agent: bool, sheet: Sheet) {
        self.rules
            .extend(sheet.rules.into_iter().map(|rule| (agent, rule)));
        self.keyframes.extend(sheet.keyframes);
        self.fonts.extend(sheet.fonts);
        self.urls.extend(sheet.urls);
        self.notes.extend(sheet.notes);
        self.registered.extend(sheet.registered);
    }

    pub fn keyframes(&self, name: &str) -> Option<&Keyframes> {
        self.keyframes
            .iter()
            .rev()
            .find(|frames| frames.name == name)
    }

    fn selector(&self, (rule, selector): (usize, usize)) -> &Selector {
        &self.rules[rule].1.selectors.all[selector]
    }

    fn place(&self, rule: usize) -> String {
        self.rules[rule].1.place()
    }

    pub fn sensitive<E: Element>(&self, element: E) -> u8 {
        let mut all = 0;
        for (rule, group, whole) in &self.stateful {
            all |= group.sensitive(element, *whole);
            element.blame(|| self.place(*rule));
        }
        all
    }

    pub fn matched<E: Element>(
        &self,
        element: E,
        tags: &[&str],
        classes: &[&str],
        generated: Option<Generated>,
        around: &Around<'_>,
    ) -> Vec<Match> {
        element.spend(classes.len());
        let tags = tags.iter().map(|tag| Key::Tag((*tag).into()));
        let classes = classes.iter().map(|class| Key::Class((*class).into()));
        let keys = std::iter::once(Key::Any).chain(tags).chain(classes);
        let mut specificities: BTreeMap<usize, u32> = BTreeMap::new();
        for place in keys.filter_map(|key| self.index.get(&key)).flatten() {
            let selector = self.selector(*place);
            element.spend(1);
            if selector.generated == generated && selector.matches(element, false) {
                let held = specificities.entry(place.0).or_insert(0);
                *held = (*held).max(selector.specificity);
            }
            element.blame(|| self.place(place.0));
        }
        let mut found = Vec::new();
        for (rule, specificity) in specificities {
            let (agent, rule) = &self.rules[rule];
            let open = |gate: &Rc<Gate>| match &**gate {
                Gate::Media(media) => media::holds(media, around.screen),
                Gate::Container(container) => {
                    let names = around.containers.iter().map(|held| 1 + held.names.len());
                    element.spend(container.cost + names.sum::<usize>());
                    container.holds(around.containers)
                }
            };
            element.spend(rule.gates.len() + rule.declarations.len());
            element.blame(|| rule.place());
            if rule.gates.iter().all(open) {
                let origin = if *agent { Origin::Agent } else { Origin::App };
                found.extend(rule.declarations.iter().map(|declaration| Match {
                    important: declaration.important,
                    origin,
                    layer: self.layers[rule.layer],
                    specificity,
                    declaration: declaration.clone(),
                }));
            }
        }
        ordered(&mut found);
        found
    }
}

pub fn ordered(matched: &mut [Match]) {
    matched.sort_by_key(|held| {
        (
            held.important,
            held.origin,
            if held.important {
                u32::MAX - held.layer
            } else {
                held.layer
            },
            held.specificity,
            held.declaration.id,
        )
    });
}
