#![expect(
    clippy::missing_safety_doc,
    reason = "one contract for all: `json` is null or `len` readable bytes; `tree` is null or a \
              handle from `new` that no `free` has taken; `out` is null or `out_len` initialised \
              floats nobody else uses during the call; `measure` reads the bands it is given, writes at most as many floats as `slot` \
              holds and returns; only where the height in `slot` is negative before the call may it stay so"
)]

use crate::floats::{Band, Floated};
use crate::tree::{Asked, Available, FIELDS, LayoutTree, Measured};
use serde_json::Value;
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};

pub type MeasureFn = extern "C" fn(u32, f32, f32, f32, f32, f32, *const f32, i32, *mut f32, u32);

pub struct Handle(RefCell<LayoutTree>);

const ANSWER: usize = 5;
const BAND: usize = 3;
const FLOATED: usize = 4;
const LONGEST: f32 = 1e6;
const UNKNOWN: f32 = -1.0;
const MIN_CONTENT: f32 = -2.0;
const MAX_CONTENT: f32 = -3.0;
const UNWANTED: f32 = -1.0;

fn guarded<T>(fallback: T, body: impl FnOnce() -> Option<T>) -> T {
    catch_unwind(AssertUnwindSafe(body))
        .ok()
        .flatten()
        .unwrap_or(fallback)
}

unsafe fn read(json: *const u8, len: usize) -> Option<Value> {
    if json.is_null() || isize::try_from(len).is_err() {
        return None;
    }
    serde_json::from_slice(unsafe { std::slice::from_raw_parts(json, len) }).ok()
}

fn space(value: f32) -> Available {
    match value {
        MIN_CONTENT => Available::MinContent,
        value if value >= 0.0 && value.is_finite() => Available::Definite(value),
        _ => Available::MaxContent,
    }
}

fn code(space: Available) -> f32 {
    match space {
        Available::Definite(px) => px.max(0.0),
        Available::MinContent => MIN_CONTENT,
        Available::MaxContent => MAX_CONTENT,
    }
}

fn answered(measure: MeasureFn, node: usize, asked: Asked) -> Measured {
    let [known_width, known_height] = asked.known.map(|known| known.unwrap_or(UNKNOWN));
    let [width, height] = asked.room.map(code);
    let basis = asked.basis.unwrap_or(UNKNOWN);
    let bands: Vec<f32> = asked.around.iter().flatten().flat_map(edges).collect();
    let count = asked.around.as_ref().map_or(-1, |bands| bands.len() as i32);
    let mut answer = vec![0.0; ANSWER + asked.floats * FLOATED];
    if asked.width_only {
        answer[1] = UNWANTED;
    }
    answer[2] = UNKNOWN;
    measure(
        node as u32,
        known_width,
        known_height,
        width,
        height,
        basis,
        bands.as_ptr(),
        count,
        answer.as_mut_ptr(),
        asked.floats as u32,
    );
    let (sizes, floats) = answer.split_at(ANSWER);
    Measured {
        width: sizes[0],
        height: sizes[1],
        reach: sizes[3],
        deep: sizes[4],
        baseline: (sizes[2] >= 0.0).then_some(sizes[2]),
        floats: floats.as_chunks().0.iter().map(floated).collect(),
    }
}

fn edges(band: &Band) -> [f32; BAND] {
    [band.y, band.x, band.width]
}

fn floated(given: &[f32; FLOATED]) -> Floated {
    let extent = |at: usize| match given[at].is_finite() {
        true => given[at].clamp(0.0, LONGEST),
        false => 0.0,
    };
    Floated {
        y: extent(0),
        width: extent(1),
        height: extent(2),
        right: given[3] > 0.0,
    }
}

#[cfg_attr(not(test), unsafe(no_mangle))]
pub unsafe extern "C" fn liquid_app_layout_new(json: *const u8, len: usize) -> *mut Handle {
    guarded(std::ptr::null_mut(), || {
        let tree = LayoutTree::new(&unsafe { read(json, len) }?)?;
        Some(Box::into_raw(Box::new(Handle(RefCell::new(tree)))))
    })
}

#[cfg_attr(not(test), unsafe(no_mangle))]
pub unsafe extern "C" fn liquid_app_layout_style(
    tree: *const Handle,
    node: u32,
    json: *const u8,
    len: usize,
) -> bool {
    guarded(false, || {
        let mut tree = unsafe { tree.as_ref() }?.0.try_borrow_mut().ok()?;
        let style = unsafe { read(json, len) }?;
        tree.set_style(node as usize, &style)?;
        Some(true)
    })
}

#[cfg_attr(not(test), unsafe(no_mangle))]
pub unsafe extern "C" fn liquid_app_layout_dirty(tree: *const Handle, node: u32) -> bool {
    guarded(false, || {
        let mut tree = unsafe { tree.as_ref() }?.0.try_borrow_mut().ok()?;
        tree.mark_dirty(node as usize);
        Some(true)
    })
}

#[cfg_attr(not(test), unsafe(no_mangle))]
pub unsafe extern "C" fn liquid_app_layout_compute(
    tree: *const Handle,
    width: f32,
    height: f32,
    fit: bool,
    measure: Option<MeasureFn>,
    out: *mut f32,
    out_len: usize,
) -> bool {
    guarded(false, || {
        let mut tree = unsafe { tree.as_ref() }?.0.try_borrow_mut().ok()?;
        let measure = measure?;
        if out.is_null() || !out.is_aligned() || out_len != tree.len() * FIELDS {
            return None;
        }
        let room = [space(width), space(height)];
        tree.compute(room, fit, &mut |node, asked| answered(measure, node, asked))?;
        tree.write(unsafe { std::slice::from_raw_parts_mut(out, out_len) });
        Some(true)
    })
}

#[cfg_attr(not(test), unsafe(no_mangle))]
pub unsafe extern "C" fn liquid_app_layout_free(tree: *mut Handle) {
    guarded((), || {
        if !tree.is_null() {
            drop(unsafe { Box::from_raw(tree) });
        }
        None
    });
}
