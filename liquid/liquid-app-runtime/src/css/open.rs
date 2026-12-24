use super::font_face::Descriptors;
use super::layers::Layers;
use super::media::{self, Screen};
use super::registered::Registered;
use super::sheet::{Gate, Keyframes};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

#[derive(Clone, Debug, Default)]
pub struct Terms {
    pub gates: Vec<Rc<Gate>>,
    pub layer: usize,
}

impl Terms {
    fn queries(&self) -> impl Iterator<Item = &media::Media> {
        self.gates.iter().filter_map(|gate| match &**gate {
            Gate::Media(media) => Some(media),
            Gate::Container(_) => None,
        })
    }

    pub fn is_conditional(&self) -> bool {
        self.queries().next().is_some()
    }

    pub fn hold(&self, screen: Screen) -> bool {
        self.queries().all(|media| media::holds(media, screen))
    }
}

#[derive(Debug, Default)]
pub struct Defined {
    pub layers: Layers,
    pub keyframes: Vec<Keyframes>,
    pub fonts: Vec<Descriptors>,
    pub registered: Vec<(String, Registered, Terms)>,
}

pub struct Open<'s> {
    pub layers: Vec<u32>,
    pub registered: BTreeMap<&'s str, &'s Registered>,
    pub fonts: Vec<Option<u32>>,
    frames: HashMap<&'s str, Option<&'s Keyframes>>,
}

impl Defined {
    pub fn open(&self, screen: Screen) -> Open<'_> {
        let layers = self.layers.ranks(screen);
        let rank = |terms: &Terms| terms.hold(screen).then(|| layers[terms.layer]);
        let mut frames: HashMap<&str, (u32, Option<&Keyframes>)> = HashMap::new();
        for found in &self.keyframes {
            let held = frames.entry(&found.name).or_default();
            if let Some(rank) = rank(&found.terms).filter(|rank| *rank >= held.0) {
                *held = (rank, Some(found));
            }
        }
        let mut registered: BTreeMap<&str, (u32, &Registered)> = BTreeMap::new();
        for (name, known, terms) in &self.registered {
            let held = registered.get(name.as_str()).map_or(0, |held| held.0);
            if let Some(rank) = rank(terms).filter(|rank| *rank >= held) {
                registered.insert(name, (rank, known));
            }
        }
        let fonts = self.fonts.iter().map(|font| rank(&font.terms)).collect();
        let frames = frames.into_iter().map(|(name, held)| (name, held.1));
        let known = registered.into_iter().map(|(name, held)| (name, held.1));
        Open {
            frames: frames.collect(),
            registered: known.collect(),
            fonts,
            layers,
        }
    }
}

impl<'s> Open<'s> {
    pub fn keyframes(&self, name: &str) -> Option<Option<&'s Keyframes>> {
        self.frames.get(name).copied()
    }
}
