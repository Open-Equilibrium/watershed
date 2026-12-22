use crate::seen::Seen;
use serde_json::{Map, Value};
use taffy::prelude::*;

#[derive(Clone, Copy, Debug, Default)]
pub struct Limits {
    least: Option<AvailableSpace>,
    most: Option<AvailableSpace>,
}

fn content(given: &Map<String, Value>, name: &str) -> Option<AvailableSpace> {
    match given.get(name)?.as_str()? {
        "min-content" => Some(AvailableSpace::MinContent),
        "max-content" | "fit-content" => Some(AvailableSpace::MaxContent),
        _ => None,
    }
}

impl Limits {
    pub fn read(given: &Map<String, Value>) -> Option<Self> {
        let limits = Self {
            least: content(given, "min-width"),
            most: content(given, "max-width"),
        };
        (limits.least.is_some() || limits.most.is_some()).then_some(limits)
    }

    pub fn free(self, style: &mut Style) {
        if self.least.is_some() {
            style.min_size.width = LengthPercentageAuto::auto();
        }
        if self.most.is_some() {
            style.max_size.width = LengthPercentageAuto::auto();
        }
    }

    pub fn measured(self, mut width: impl FnMut(AvailableSpace) -> f32) -> [Option<f32>; 2] {
        [self.least, self.most].map(|space| space.map(&mut width))
    }
}

pub fn hold(style: &mut Style, seen: Option<&mut Seen>, [least, most]: [Option<f32>; 2]) {
    let views = seen.map(|seen| {
        let Seen {
            block,
            flex,
            grid,
            loose,
            sizing,
        } = seen;
        let views = [block, flex, grid, loose];
        views.into_iter().chain(sizing)
    });
    for view in std::iter::once(style).chain(views.into_iter().flatten()) {
        let limit = |found: Option<f32>, own| found.map_or(own, LengthPercentageAuto::length);
        view.min_size.width = limit(least, view.min_size.width);
        view.max_size.width = limit(most, view.max_size.width);
    }
}
