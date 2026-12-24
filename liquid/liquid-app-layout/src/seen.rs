use crate::length::number;
use serde_json::{Map, Value};
use taffy::Overflow;
use taffy::prelude::*;
use taffy::style::ExpandedLengthPercentageAuto;

pub struct Seen {
    pub block: Style,
    pub flex: Style,
    pub grid: Style,
    pub sizing: Option<Style>,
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
            sizing: None,
            loose: placed,
            flex: shaped(unsized_box),
        }));
    }
    if let Some(share) = ratio {
        let mut placed = shaped(unsized_box);
        if style.size.width == free && style.size.height != free {
            placed.size.width = Dimension::max_content();
        }
        let mut celled = placed.clone();
        let mut sizing = None;
        let limitless = style.max_size.width.is_auto();
        let stretched = style.align_self == Some(AlignItems::STRETCH);
        if style.size.width != free && style.size.height == free && !stretched {
            sizing = Some(celled.clone());
            celled.size.height = Dimension::max_content();
        }
        if unsized_box && limitless && !stretched {
            celled.size.height = Dimension::max_content();
            celled.aspect_ratio = None;
            for limit in [&mut celled.min_size, &mut celled.max_size] {
                if limit.width.is_auto()
                    && let ExpandedLengthPercentageAuto::Length(height) = limit.height.expand()
                {
                    limit.width = LengthPercentageAuto::length(height * share);
                }
            }
            sizing = Some(Style {
                size: style.size,
                ..celled.clone()
            });
        }
        return Some(Box::new(Seen {
            block: placed,
            grid: celled,
            sizing,
            loose: shaped(true),
            flex: shaped(unsized_box && (style.box_sizing == BoxSizing::BorderBox || bare(style))),
        }));
    }
    if given.contains_key("shrinks") && style.size.width == free {
        let mut placed = style.clone();
        placed.size.width = Dimension::fit_content();
        return Some(Box::new(Seen {
            block: placed,
            loose: style.clone(),
            grid: style.clone(),
            sizing: None,
            flex: style.clone(),
        }));
    }
    None
}

fn bare(style: &Style) -> bool {
    let none = Rect::zero();
    style.padding == none && style.border == none
}

pub fn asked(style: &Style, seen: Option<&Seen>) -> Option<Box<Style>> {
    let least = !style.min_size.width.is_auto() && style.size.width.is_auto();
    (least && style.display != Display::None).then(|| {
        let mut asked = seen.map_or(style, |seen| &seen.grid).clone();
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
