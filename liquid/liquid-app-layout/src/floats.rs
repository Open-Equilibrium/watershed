use taffy::prelude::*;
use taffy::{BlockContext, BlockFormattingContext, Clear, Float, FloatDirection};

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

pub fn bands(block: &BlockContext<'_>, circle: impl Fn(usize) -> Option<Float>) -> Vec<Band> {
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
            break;
        }
    }
    let [first, last] = bands.as_slice() else {
        return bands;
    };
    let start = BlockFormattingContext::new()
        .root_block_context()
        .float_mark();
    let mut placed = block.floats_placed_since(start);
    let Some((id, at)) = placed.next() else {
        return bands;
    };
    if id == 0 || placed.next().is_some() {
        return bands;
    }
    let Some(side) = circle(id as usize) else {
        return bands;
    };
    let left = side == Float::Left;
    let width = if left {
        first.x - at.x
    } else {
        last.x + last.width - at.x
    };
    let height = last.y - at.y;
    if width <= 0.0 || height <= 0.0 || first.y < at.y {
        return bands;
    }
    let radius_squared = (width * width + height * height) / 8.0;
    let middle = at.y + height * 0.5;
    let count = (last.y - first.y).ceil().clamp(1.0, 256.0) as usize;
    let step = (last.y - first.y) / count as f32;
    let mut curved = Vec::with_capacity(count + 1);
    for index in 0..count {
        let y = first.y + step * index as f32;
        let distance = middle - middle.clamp(y, y + step);
        let half = (radius_squared - distance * distance).max(0.0).sqrt();
        let gained = (width * 0.5 - half).max(0.0).min(last.width - first.width);
        curved.push(Band {
            y,
            x: if left { first.x - gained } else { first.x },
            width: first.width + gained,
        });
    }
    curved.push(*last);
    curved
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
