#![expect(
    clippy::missing_safety_doc,
    reason = "one contract for all: `json` is null or `len` readable bytes; `tree` is null or a \
              handle from `new` that no `free` has taken; `out` is null or `out_len` initialised \
              floats nobody else uses during the call; `measure` writes three floats and returns"
)]

use crate::tree::{Asked, Available, FIELDS, LayoutTree, Measured};
use serde_json::Value;
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};

pub type MeasureFn = extern "C" fn(u32, f32, f32, f32, f32, f32, *mut f32);

pub struct Handle(RefCell<LayoutTree>);

const UNKNOWN: f32 = -1.0;
const MIN_CONTENT: f32 = -2.0;
const MAX_CONTENT: f32 = -3.0;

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
    let mut answer = [0.0, 0.0, UNKNOWN];
    let slot = answer.as_mut_ptr();
    measure(
        node as u32,
        known_width,
        known_height,
        width,
        height,
        basis,
        slot,
    );
    let [width, height, baseline] = answer;
    Measured {
        width,
        height,
        baseline: (baseline >= 0.0).then_some(baseline),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn liquid_app_layout_new(json: *const u8, len: usize) -> *mut Handle {
    guarded(std::ptr::null_mut(), || {
        let tree = LayoutTree::new(&unsafe { read(json, len) }?)?;
        Some(Box::into_raw(Box::new(Handle(RefCell::new(tree)))))
    })
}

#[unsafe(no_mangle)]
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

#[unsafe(no_mangle)]
pub unsafe extern "C" fn liquid_app_layout_dirty(tree: *const Handle, node: u32) -> bool {
    guarded(false, || {
        let mut tree = unsafe { tree.as_ref() }?.0.try_borrow_mut().ok()?;
        tree.mark_dirty(node as usize);
        Some(true)
    })
}

#[unsafe(no_mangle)]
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

#[unsafe(no_mangle)]
pub unsafe extern "C" fn liquid_app_layout_free(tree: *mut Handle) {
    guarded((), || {
        if !tree.is_null() {
            drop(unsafe { Box::from_raw(tree) });
        }
        None
    });
}
