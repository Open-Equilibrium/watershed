use super::assets::{Drawings, keep};
use super::cascade::Around;
use super::faces::Faces;
use super::font_face::Source;
use super::media;
use super::open::Defined;
use super::selector::{Element, Generated, Key, Selector, Selectors};
use super::sheet::{AGENT_PATH, Declaration, Gate, Ids, Rule, Sheet, is_wide, name_layers, parse};
use super::variables::is_personal;
use crate::error::build;
use crate::{AppError, AppSource, Asset};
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
    pub defined: Defined,
    pub urls: Vec<(String, String)>,
    pub drawings: Drawings,
    pub notes: Vec<String>,
    pub faces: Faces,
    index: HashMap<Key, Vec<(usize, usize)>>,
    stateful: Vec<(usize, Selectors, bool)>,
    pub contained: bool,
    pub personal: bool,
    gated: Option<String>,
}

impl Styles {
    pub fn new(files: &[(&str, &str)]) -> Result<Self, AppError> {
        Self::in_order(files.iter().map(|(path, source)| (*path, *source, true)))
    }

    pub fn in_order<'f>(
        files: impl Iterator<Item = (&'f str, &'f str, bool)>,
    ) -> Result<Self, AppError> {
        let mut ids = Ids::default();
        let mut styles = Self::default();
        styles.add(true, parse(AGENT_PATH, AGENT, &mut ids)?);
        for (path, source, is_last) in files {
            match is_last {
                true => styles.add(false, parse(path, source, &mut ids)?),
                false => name_layers(path, source, &mut ids)?,
            }
        }
        styles.defined.layers = ids.layers;
        let gates = styles.rules.iter().flat_map(|(_, rule)| &rule.terms.gates);
        let mut gates = gates.map(|gate| matches!(**gate, Gate::Container(_)));
        styles.contained = gates.any(|contained| contained);
        let steps = styles
            .defined
            .keyframes
            .iter()
            .flat_map(|frames| &frames.steps);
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

    pub fn for_a_file(path: &str, rules: &str) -> Result<Self, AppError> {
        let styles = Self::new(&[(path, rules)])?;
        let link = styles.urls.first().map(|(_, place)| place.clone());
        let fonts = &styles.defined.fonts;
        let refused = [
            (styles.gated.clone(), "@media and @container"),
            (link, "url() of a file"),
            (fonts.first().map(|font| font.place.clone()), "@font-face"),
        ];
        for (place, what) in refused {
            if let Some(place) = place {
                return Err(build(format!(
                    "{place}: {what} does not work in the <style> of an SVG file; write the drawing as <svg> in the App and its rules in a stylesheet of the App"
                )));
            }
        }
        Ok(styles)
    }

    pub fn learn(&mut self, app: &AppSource) -> Result<(), AppError> {
        for (index, font) in self.defined.fonts.iter_mut().enumerate() {
            let mut missing = None;
            for source in std::mem::take(&mut font.sources) {
                match source {
                    Source::Local(family, weight, italic) => {
                        font.local.get_or_insert((family, weight, italic));
                    }
                    Source::File(name) if app.has(&name) => {
                        font.file = Some(name);
                        break;
                    }
                    Source::File(name) => missing = Some(name),
                }
            }
            if let (None, None, Some(name)) = (&font.file, font.local, missing) {
                return Err(build(format!("{}: the App has no file {name}", font.place)));
            }
            if !cfg!(target_os = "macos") && font.file.is_some() {
                font.local = None;
            }
            let file = font.file.as_ref().filter(|_| font.local.is_none());
            let facts = file.and_then(|name| app.assets.get(name));
            let measures = match facts {
                Some(Asset::Font(facts)) => facts.measures.as_ref(),
                _ => None,
            };
            self.faces.learn(index, font.clone(), measures);
        }
        Ok(())
    }

    fn add(&mut self, agent: bool, sheet: Sheet) {
        self.gated = self.gated.take().or(sheet.gated.filter(|_| !agent));
        self.rules
            .extend(sheet.rules.into_iter().map(|rule| (agent, rule)));
        self.defined.keyframes.extend(sheet.defined.keyframes);
        self.defined.fonts.extend(sheet.defined.fonts);
        self.urls.extend(sheet.urls);
        for (name, held) in sheet.drawings {
            keep(&mut self.drawings, name, held);
        }
        self.notes.extend(sheet.notes);
        self.defined.registered.extend(sheet.defined.registered);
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
                    container.holds(around)
                }
            };
            element.spend(rule.terms.gates.len() + rule.declarations.len());
            element.blame(|| rule.place());
            if rule.terms.gates.iter().all(open) {
                let origin = if *agent { Origin::Agent } else { Origin::App };
                found.extend(rule.declarations.iter().map(|declaration| Match {
                    important: declaration.important,
                    origin,
                    layer: around.open.layers[rule.terms.layer],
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

pub fn settled<'m>(
    matched: impl Iterator<Item = &'m Match>,
) -> BTreeMap<&'m str, &'m Rc<Declaration>> {
    let (mut set, mut before, mut group) = (BTreeMap::new(), BTreeMap::new(), None);
    for held in matched {
        let (own, declaration) = ((held.important, held.origin, held.layer), &held.declaration);
        if group.replace(own) != Some(own) {
            before.clear();
        }
        let name = declaration.name.as_str();
        let earlier = *before.entry(name).or_insert(set.get(name).copied());
        match (is_wide(&declaration.value), earlier) {
            (Some("revert-layer"), None) => set.remove(name),
            (Some("revert-layer"), Some(earlier)) => set.insert(name, earlier),
            _ => set.insert(name, declaration),
        };
    }
    set
}
