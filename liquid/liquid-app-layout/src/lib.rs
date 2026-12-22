mod columns;
mod ffi;
mod grid;
mod legend;
mod length;
mod limits;
mod replaced;
mod seen;
mod style;
mod table;
mod tree;
mod units;

pub use ffi::{
    Handle, MeasureFn, liquid_app_layout_compute, liquid_app_layout_dirty, liquid_app_layout_free,
    liquid_app_layout_new, liquid_app_layout_style,
};
pub use tree::{Asked, Available, FIELDS, LayoutTree, Measured};

pub const MAX_BOXES: usize = 8_192;
pub const MAX_BOX_DEPTH: usize = 64;
pub const MAX_GRID_LINES: usize = 500;
pub const MAX_LAYOUT_STEPS: usize = 2_000_000;

#[cfg(test)]
mod tests;
