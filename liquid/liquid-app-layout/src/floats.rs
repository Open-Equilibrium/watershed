use taffy::prelude::*;
use taffy::{BlockContext, Clear, FloatDirection};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub y: f32,
    pub x: f32,
    pub width: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Floated {
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub right: bool,
}

pub fn bands(block: &BlockContext<'_>) -> Vec<Band> {
    let mut bands = Vec::new();
    let mut after = None;
    loop {
        let slot = block.find_content_slot(0.0, 0.0, Clear::None, after);
        bands.push(Band {
            y: slot.y,
            x: slot.x,
            width: slot.width,
        });
        after = slot.segment_id;
        if after.is_none() {
            return bands;
        }
    }
}

pub fn place(block: &mut BlockContext<'_>, floats: &[Floated]) {
    for float in floats {
        let size = Size {
            width: float.width,
            height: float.height,
        };
        let side = match float.right {
            true => FloatDirection::Right,
            false => FloatDirection::Left,
        };
        block.place_floated_box(0, size, float.y, side, Clear::None, false);
    }
}

pub fn bottom(floats: &[Floated]) -> f32 {
    floats
        .iter()
        .fold(0.0, |most, float| most.max(float.y + float.height))
}
