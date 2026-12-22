use crate::length::number;
use serde_json::{Map, Value};
use taffy::Overflow;
use taffy::prelude::*;

pub struct Seen {
    pub block: Style,
    pub flex: Style,
    pub grid: Style,
    pub loose: Style,
}

pub fn ratio(given: &Map<String, Value>) -> Option<f32> {
    let ratio = given.get("aspect-ratio").and_then(number);
    ratio.filter(|ratio| *ratio > 0.0)
}

pub fn seen(style: &Style, given: &Map<String, Value>, ratio: Option<f32>) -> Option<Box<Seen>> {
    let free = Dimension::auto();
    let unsized_box = style.size == Size::auto();
    let shaped = |keep: bool| Style {
        aspect_ratio: ratio.filter(|_| keep),
        ..style.clone()
    };
    if given.contains_key("natural") {
        let placed = replaced(style);
        return Some(Box::new(Seen {
            block: placed.clone(),
            grid: placed.clone(),
            loose: placed,
            flex: shaped(unsized_box),
        }));
    }
    if ratio.is_some() {
        let mut placed = shaped(unsized_box);
        if style.size.width == free && style.size.height != free {
            placed.size.width = Dimension::max_content();
        }
        let mut grid = placed.clone();
        let free = Size::auto();
        let limitless = style.min_size.height.is_auto() && style.max_size == free;
        if unsized_box && limitless && style.align_self != Some(AlignItems::STRETCH) {
            grid.aspect_ratio = None;
            grid.size.height = Dimension::max_content();
        }
        return Some(Box::new(Seen {
            block: placed,
            grid,
            loose: shaped(true),
            flex: shaped(unsized_box),
        }));
    }
    if given.contains_key("shrinks") && style.size.width == free {
        let mut placed = style.clone();
        placed.size.width = Dimension::fit_content();
        return Some(Box::new(Seen {
            block: placed,
            loose: style.clone(),
            grid: style.clone(),
            flex: style.clone(),
        }));
    }
    None
}

pub fn asked(style: &Style) -> Option<Box<Style>> {
    let least = !style.min_size.width.is_auto() && style.size.width.is_auto();
    (least && style.display != Display::None).then(|| {
        let mut asked = style.clone();
        asked.overflow.x = Overflow::Hidden;
        Box::new(asked)
    })
}

fn replaced(style: &Style) -> Style {
    let stretched = |own, size: Dimension| match own {
        Some(AlignItems::STRETCH) if size != Dimension::auto() => Some(AlignItems::START),
        own => own,
    };
    let free = Style::<String>::DEFAULT;
    Style {
        justify_self: stretched(style.justify_self, style.size.width),
        align_self: stretched(style.align_self, style.size.height),
        size: free.size,
        min_size: free.min_size,
        max_size: free.max_size,
        aspect_ratio: None,
        ..style.clone()
    }
}
